import json
from pathlib import Path

import pytest

from tools.parity.gen import canonical, generate, replay

FIXTURE = Path(__file__).resolve().parents[2] / "crates/glitch-parity/tests/fixtures/fee.jsonl"


def test_seeded_vectors_match_committed_accounting_and_rejections() -> None:
    vectors = list(generate(167, 16))
    assert "\n".join(map(canonical, vectors)) + "\n" == FIXTURE.read_text(encoding="utf-8")
    assert vectors[0]["expected"] == {"fee": "0.00001"}
    assert vectors[1]["expected"] == {"error": "invalid_price"}
    serial = list(replay(vectors, parallel=False))
    assert serial == list(replay(vectors, parallel=True))
    assert json.loads(serial[0])["result"] == {"fee": "0.00001"}


def test_python_replay_rejects_one_fee_unit_difference() -> None:
    vector = next(generate(167, 1))
    vector["expected"] = {"fee": "0.00000"}
    with pytest.raises(ValueError, match="fee-000000"):
        list(replay([vector], parallel=False))
