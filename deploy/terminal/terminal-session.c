#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/landlock.h>
#include <linux/seccomp.h>
#include <poll.h>
#include <pty.h>
#include <signal.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#if defined(__x86_64__) && !defined(__ILP32__)
#define NATIVE_ARCH AUDIT_ARCH_X86_64
#elif defined(__aarch64__) && __BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__
#define NATIVE_ARCH AUDIT_ARCH_AARCH64
#else
#error Terminal seccomp filter requires native x86-64 or little-endian arm64
#endif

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
static void terminate_tree(FILE *children)
{
    for (;;) {
        rewind(children);
        int pid;
        while (fscanf(children, "%d", &pid) == 1) {
            if (pid > 0)
                kill(pid, SIGKILL);
        }
        pid_t reaped;
        do {
            reaped = waitpid(-1, NULL, WNOHANG);
        } while (reaped > 0);
        if (reaped < 0 && errno == ECHILD)
            return;
        const struct timespec pause = {.tv_nsec = 20 * 1000 * 1000};
        nanosleep(&pause, NULL);
    }
}

static int restrict_resource_limits(void)
{
    struct sock_filter instructions[] = {
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, arch)),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, NATIVE_ARCH, 1, 0),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_KILL_PROCESS),
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr)),
        // The x32 ABI shares the x86-64 audit architecture. Deny its syscall bit.
        BPF_JUMP(BPF_JMP | BPF_JSET | BPF_K, 0x40000000, 3, 0),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_prlimit64, 0, 3),
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, args[0])),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, 0, 1, 0),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EPERM),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
    };
    const struct sock_fprog filter = {
        .len = sizeof instructions / sizeof instructions[0],
        .filter = instructions,
    };
    return prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &filter);
}

static void relay(int master, pid_t shell)
{
    bool escaped = false;
    const time_t start = monotonic_seconds();
    time_t lease = start;
    struct pollfd fds[] = {{STDIN_FILENO, POLLIN, 0}, {master, POLLIN, 0}};
    unsigned char bytes[256], input[sizeof bytes];
    unsigned char dimensions[4];
    unsigned int resize_bytes = 0;

    while (!stopping) {
        time_t now = monotonic_seconds();
        if (now < 0 || start < 0 || now - lease >= 10 || now - start >= 1800)
            return;
        if (poll(fds, 2, 200) < 0) {
            if (errno == EINTR)
                continue;
            return;
        }
        if (fds[0].revents) {
            ssize_t count = read(STDIN_FILENO, bytes, sizeof bytes);
            if (count <= 0)
                return;
            size_t length = 0;
            for (ssize_t i = 0; i < count; ++i) {
                unsigned char byte = bytes[i];
                if (resize_bytes) {
                    dimensions[sizeof dimensions - resize_bytes--] = byte;
                    if (!resize_bytes) {
                        const struct winsize size = {
                            .ws_col = (dimensions[0] << 8) | dimensions[1],
                            .ws_row = (dimensions[2] << 8) | dimensions[3],
                        };
                        if (!size.ws_col || size.ws_col > 500 || !size.ws_row || size.ws_row > 500
                            || ioctl(master, TIOCSWINSZ, &size) < 0)
                            return;
                    }
                } else if (escaped) {
                    escaped = false;
                    if (byte == 2)
                        lease = monotonic_seconds();
                    else if (byte == 0)
                        input[length++] = 0;
                    else if (byte == 3)
                        resize_bytes = sizeof dimensions;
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
    if (getuid() == 0 || geteuid() == 0 || getgid() == 0 || getegid() == 0) {
        fputs("Terminal supervisor requires a non-root user and group\n", stderr);
        return EXIT_FAILURE;
    }
    if (isatty(STDIN_FILENO) || isatty(STDOUT_FILENO) || isatty(STDERR_FILENO)) {
        fputs("Terminal supervisor requires a pipe transport\n", stderr);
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

    struct sigaction action = {.sa_handler = stop};
    sigemptyset(&action.sa_mask);
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) < 0
        || prctl(PR_SET_DUMPABLE, 0, 0, 0, 0) < 0
        || prctl(PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) < 0
        || sigaction(SIGTERM, &action, NULL) < 0
        || sigaction(SIGHUP, &action, NULL) < 0
        || sigaction(SIGPIPE, &action, NULL) < 0)
        return EXIT_FAILURE;

    FILE *children = fopen("/proc/thread-self/children", "re");
    char children_buffer[1024];
    if (!children || setvbuf(children, children_buffer, _IOFBF, sizeof children_buffer))
        return EXIT_FAILURE;
    int master, setup[2];
    if (pipe2(setup, O_CLOEXEC) < 0)
        return EXIT_FAILURE;
    const struct winsize initial_size = {.ws_row = 24, .ws_col = 80};
    pid_t shell = forkpty(&master, NULL, NULL, &initial_size);
    if (shell < 0)
        return EXIT_FAILURE;
    if (shell == 0) {
        close(setup[0]);
        if (syscall(SYS_landlock_restrict_self, ruleset, 0) < 0
            || restrict_resource_limits() < 0)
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
    const unsigned char ready = 3;
    if (child_ready && fcntl(master, F_SETFL, O_NONBLOCK) == 0
        && fcntl(STDOUT_FILENO, F_SETFL, O_NONBLOCK) == 0
        && write_all(STDOUT_FILENO, &ready, 1))
        relay(master, shell);
    terminate_tree(children);
    fclose(children);
    close(master);
    return child_ready ? EXIT_SUCCESS : EXIT_FAILURE;
}
