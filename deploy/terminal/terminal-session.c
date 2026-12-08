#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/landlock.h>
#include <poll.h>
#include <pty.h>
#include <signal.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <termios.h>
#include <time.h>
#include <unistd.h>

static volatile sig_atomic_t stopping;

static void stop(int signal_number)
{
    (void)signal_number;
    stopping = 1;
}

static time_t monotonic_seconds(void)
{
    struct timespec now;
    if (clock_gettime(CLOCK_MONOTONIC, &now) < 0)
        return -1;
    return now.tv_sec;
}

static bool write_all(int fd, const unsigned char *data, size_t count)
{
    while (count && !stopping) {
        struct pollfd output = {fd, POLLOUT, 0};
        if (poll(&output, 1, 1000) <= 0)
            return false;
        ssize_t written = write(fd, data, count);
        if (written <= 0)
            return false;
        data += written;
        count -= (size_t)written;
    }
    return count == 0;
}

/* Linux reparents orphaned descendants to the nearest living subreaper.
 * Reap only after signalling direct children, so none of those PIDs can
 * be reused between enumeration and kill. Repeat for newly adopted children.
 */
static void terminate_tree(void)
{
    for (;;) {
        FILE *children = fopen("/proc/thread-self/children", "r");
        if (children) {
            int pid;
            while (fscanf(children, "%d", &pid) == 1) {
                if (pid > 0)
                    kill(pid, SIGKILL);
            }
            fclose(children);
        }
        pid_t reaped;
        do {
            reaped = waitpid(-1, NULL, WNOHANG);
        } while (reaped > 0);
        if (reaped < 0 && errno == ECHILD)
            return;
        poll(NULL, 0, 20);
    }
}

static void relay(int master, pid_t shell)
{
    bool escaped = false;
    const time_t start = monotonic_seconds();
    time_t lease = start;
    struct winsize size, previous = {0};
    struct pollfd fds[] = {{STDIN_FILENO, POLLIN, 0}, {master, POLLIN, 0}};
    unsigned char bytes[256], input[sizeof bytes];

    while (!stopping) {
        time_t now = monotonic_seconds();
        if (now < 0 || start < 0 || now - lease >= 10 || now - start >= 1800)
            return;
        if (poll(fds, 2, 200) < 0) {
            if (errno == EINTR)
                continue;
            return;
        }
        if (ioctl(STDIN_FILENO, TIOCGWINSZ, &size) == 0
            && (size.ws_row != previous.ws_row || size.ws_col != previous.ws_col)) {
            if (ioctl(master, TIOCSWINSZ, &size) < 0)
                return;
            previous = size;
        }
        if (fds[0].revents) {
            ssize_t count = read(STDIN_FILENO, bytes, sizeof bytes);
            if (count <= 0)
                return;
            size_t length = 0;
            for (ssize_t i = 0; i < count; ++i) {
                unsigned char byte = bytes[i];
                if (escaped) {
                    escaped = false;
                    if (byte == 2)
                        lease = monotonic_seconds();
                    else if (byte == 0)
                        input[length++] = 0;
                    else
                        return;
                } else if (byte == 0) {
                    escaped = true;
                } else {
                    input[length++] = byte;
                }
            }
            if (!write_all(master, input, length))
                return;
        }
        if (fds[1].revents) {
            ssize_t count = read(master, bytes, sizeof bytes);
            if (count <= 0 || !write_all(STDOUT_FILENO, bytes, (size_t)count))
                return;
        } else if (waitpid(shell, NULL, WNOHANG) != 0) {
            return;
        }
    }
}

int main(void)
{
    if (getuid() == 0 || geteuid() == 0) {
        fputs("Terminal supervisor requires a non-root user\n", stderr);
        return EXIT_FAILURE;
    }

    // The supervisor stays outside the child's Landlock signal domain so it
    // can still terminate descendants. Child job control stays within it.
    const struct landlock_ruleset_attr scope = { .scoped = LANDLOCK_SCOPE_SIGNAL };
    int ruleset = (int)syscall(SYS_landlock_create_ruleset, &scope, sizeof scope, 0);
    if (ruleset < 0) {
        fputs("Terminal supervisor requires Landlock signal scoping (ABI 6)\n", stderr);
        return EXIT_FAILURE;
    }

    struct termios original, raw;
    struct sigaction action = {.sa_handler = stop};
    sigemptyset(&action.sa_mask);
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) < 0
        || prctl(PR_SET_DUMPABLE, 0, 0, 0, 0) < 0
        || prctl(PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) < 0
        || access("/proc/thread-self/children", R_OK) < 0
        || sigaction(SIGTERM, &action, NULL) < 0
        || sigaction(SIGHUP, &action, NULL) < 0
        || sigaction(SIGPIPE, &action, NULL) < 0
        || tcgetattr(STDIN_FILENO, &original) < 0)
        return EXIT_FAILURE;
    raw = original;
    cfmakeraw(&raw);
    if (tcsetattr(STDIN_FILENO, TCSANOW, &raw) < 0)
        return EXIT_FAILURE;

    int master, setup[2];
    if (pipe2(setup, O_CLOEXEC) < 0)
        return EXIT_FAILURE;
    pid_t shell = forkpty(&master, NULL, &original, NULL);
    if (shell < 0)
        return EXIT_FAILURE;
    if (shell == 0) {
        close(setup[0]);
        if (syscall(SYS_landlock_restrict_self, ruleset, 0) < 0)
            _exit(126);
        close(ruleset);
        const unsigned char isolated = 1;
        if (write(setup[1], &isolated, 1) != 1)
            _exit(126);
        close(setup[1]);
        execl("/bin/sh", "/bin/sh", "-i", (char *)NULL);
        _exit(127);
    }

    close(ruleset);
    close(setup[1]);
    struct pollfd child_setup = {setup[0], POLLIN, 0};
    unsigned char isolated;
    bool child_ready = poll(&child_setup, 1, 1000) > 0
        && read(setup[0], &isolated, 1) == 1 && isolated == 1;
    close(setup[0]);
    const unsigned char ready = 2;
    if (child_ready && fcntl(master, F_SETFL, O_NONBLOCK) == 0
        && fcntl(STDOUT_FILENO, F_SETFL, O_NONBLOCK) == 0
        && write_all(STDOUT_FILENO, &ready, 1))
        relay(master, shell);
    terminate_tree();
    close(master);
    return child_ready ? EXIT_SUCCESS : EXIT_FAILURE;
}
