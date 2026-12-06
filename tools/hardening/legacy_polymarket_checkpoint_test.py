"""Archived Polymarket journal transitions need a durable local checkpoint."""

from importlib import import_module
from pathlib import Path
from tempfile import TemporaryDirectory

import pytest
from hypothesis import example, given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"


@settings(derandomize=True, database=None, max_examples=24, deadline=None)
@given(
    client_id=st.from_regex(r"synthetic-[A-Za-z0-9_-]{1,14}", fullmatch=True),
    status=st.sampled_from(("accepted", "unknown")),
    created_ms=st.integers(1, 1_000_000),
)
@example(client_id="synthetic-1", status="accepted", created_ms=1)
def test_acknowledgment_requires_a_durable_checkpoint(client_id: str, status: str, created_ms: int) -> None:
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        execution = import_module("quant.polymarket_execution")

    intent = {"client_id": client_id, "synthetic": True}
    fixture_address = "0x" + "0" * 40
    order_id = "synthetic-evidence" if status == "accepted" else None
    with TemporaryDirectory() as working_dir:
        path = Path(working_dir) / "journal.sqlite3"
        with execution.Journal(path, fixture_address) as journal:
            journal.begin(client_id, intent, created_ms)
        with execution.Journal(path, fixture_address) as journal:
            with pytest.raises(execution.ExecutionError, match="Unknown journal transition"):
                journal._record_submission(client_id, status, order_id)
            assert journal.get(client_id) == ("prepared", None, intent)
            journal._mark_submitting(client_id)
        with execution.Journal(path, fixture_address) as journal:
            assert journal.get(client_id) == ("submitting", None, intent)
            journal._record_submission(client_id, status, order_id)
        with execution.Journal(path, fixture_address) as journal:
            assert journal.get(client_id) == (status, order_id, intent)
