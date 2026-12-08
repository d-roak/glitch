"""Trusted launcher. Verify the systemd scope's kernel limits before exec."""

import os
import sys
from pathlib import Path


def main() -> None:
    scope, memory, *command = sys.argv[1:]
    try:
        # A unified cgroup mount and a unique leaf prove this is the new run scope.
        (membership,) = Path("/proc/self/cgroup").read_text().splitlines()
        hierarchy, controllers, group = membership.split(":", 2)
        leaf = Path("/sys/fs/cgroup") / group.lstrip("/")
        if (
            hierarchy != "0"
            or controllers
            or not group.startswith("/")
            or leaf.name != scope
            or (leaf / "memory.max").read_text().strip() != memory
            or (leaf / "memory.swap.max").read_text().strip() != "0"
        ):
            raise ValueError("unexpected kernel cgroup settings")
    except (OSError, ValueError) as error:
        raise SystemExit(f"Sandbox memory scope could not be verified: {error}") from error
    os.execve(command[0], command, {})


if __name__ == "__main__":
    main()
