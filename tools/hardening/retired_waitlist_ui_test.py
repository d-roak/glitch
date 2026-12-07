"""Generated offline replays of the archived WaitlistFlow component."""

import json
import os
import subprocess
from pathlib import Path

from hypothesis import example, given, settings
from hypothesis import strategies as st

SOURCE = Path(os.environ["GLITCH_HISTORICAL_ROOT"]) / "webapp/components/landing/WaitlistFlow.tsx"
TYPESCRIPT = Path(os.environ["GLITCH_HISTORICAL_TYPESCRIPT"])
PROBE = Path(__file__).with_name("retired_waitlist_ui_probe.cjs")
ADDRESSES = st.from_regex(r"[a-z0-9]{1,14}@fixture\.invalid", fullmatch=True)


def view(email: str, *, verified: bool, same_device: bool) -> dict[str, object]:
    result = subprocess.run(
        [
            "node",
            str(PROBE),
            str(SOURCE),
            str(TYPESCRIPT),
            json.dumps({"email": email, "verified": verified, "sameDevice": same_device}),
        ],
        env={},
        capture_output=True,
        text=True,
        check=True,
    )
    decoded = json.loads(result.stdout)
    assert isinstance(decoded, dict)
    return decoded


@settings(derandomize=True, database=None, max_examples=8, deadline=None)
@given(email=ADDRESSES, verified=st.booleans())
@example(email="a@fixture.invalid", verified=True)
def test_verified_signup_skips_pending_panel(email: str, verified: bool) -> None:
    result = view(email, verified=verified, same_device=True)
    assert result["verifiedPanel"] is verified
    assert result["pendingPanel"] is not verified


@settings(derandomize=True, database=None, max_examples=8, deadline=None)
@given(email=ADDRESSES, same_device=st.booleans())
@example(email="a@fixture.invalid", same_device=True)
def test_verification_recovers_only_same_browser_signup_email(email: str, same_device: bool) -> None:
    result = view(email, verified=True, same_device=same_device)
    assert result["verificationEmail"] == (email if same_device else "")
