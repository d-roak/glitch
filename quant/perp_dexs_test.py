from __future__ import annotations

import io
import json
from datetime import UTC, datetime
from decimal import Decimal
from pathlib import Path
from urllib.request import Request

import pytest

from quant import data, public_http
from quant.cli import main
from quant.perp_dexs import UNKNOWN_CLAMP, load_perp_dexs, parse_perp_dexs

UPDATER = "0x" + "ab" * 20
DELEGATE = "0x" + "cd" * 20
DEPLOYER = "0x" + "ef" * 20


def builder(**overrides: object) -> dict[str, object]:
    return {
        "name": "demo",
        "fullName": "Demo builder",
        "deployer": DEPLOYER,
        "oracleUpdater": UPDATER,
        "feeRecipient": None,
        "subDeployers": [["setOracle", ["0x" + "AB" * 20, DELEGATE]], ["registerAsset", [DEPLOYER]]],
        "assetToFundingClamp": [["demo:X", "0.00030000000000000001"], ["demo:ZERO", "0"]],
        "assetToStreamingOiCap": [["demo:X", "10000.25"]],
        "assetToFundingMultiplier": [["demo:X", "0.5"]],
        "assetToFundingInterestRate": [["demo:X", "-0.00891733"]],
        "deployerFeeScale": "1.25",
        "lastDeployerFeeScaleChangeTime": "2026-12-01T00:00:00",
        **overrides,
    }


def test_oracle_authority_and_exact_asset_clamps() -> None:
    native, dex, unconfigured = parse_perp_dexs(
        [None, builder(), {"name": "empty", "fullName": "Empty", "deployer": DEPLOYER}]
    )
    assert native.is_native and native.clamp("BTC") is UNKNOWN_CLAMP
    assert not native.missing_oracle_writers
    assert not dex.is_native and dex.oracle_writers == {UPDATER, DELEGATE}
    assert not dex.missing_oracle_writers
    assert dex.clamp("demo:X") == Decimal("0.00030000000000000001")
    assert dex.clamp("demo:ZERO") == Decimal(0)
    assert dex.clamp("demo:MISSING") is UNKNOWN_CLAMP
    assert dex.clamp("other:X") is UNKNOWN_CLAMP
    assert dex.asset_to_streaming_oi_cap["demo:X"] == Decimal("10000.25")
    assert dex.asset_to_funding_multiplier["demo:X"] == Decimal("0.5")
    assert dex.asset_to_funding_interest_rate["demo:X"] == Decimal("-0.00891733")
    assert dex.deployer_fee_scale == Decimal("1.25")
    assert dex.last_deployer_fee_scale_change_time == datetime(2026, 12, 1)
    assert unconfigured.missing_oracle_writers and unconfigured.clamp("empty:X") is UNKNOWN_CLAMP


@pytest.mark.parametrize(
    "response",
    [
        {},
        [],
        [builder()],
        [None, None],
        [None, builder(), builder()],
        [None, builder(name="")],
        [None, builder(extra=True)],
        [None, builder(oracleUpdater="invalid")],
        [None, builder(subDeployers=[["setOracle", "invalid"]])],
        [None, builder(subDeployers=[["setOracle", []], ["setOracle", []]])],
        [None, builder(assetToFundingClamp=[["demo:X", "0"], ["demo:X", "1"]])],
        [None, builder(assetToFundingClamp=[["demo:X", "NaN"]])],
        [None, builder(assetToFundingClamp=[["demo:X", True]])],
        [None, builder(assetToFundingClamp=[["demo:X", "-0.1"]])],
        [None, builder(assetToFundingClamp=[["other:X", "0.1"]])],
        [None, builder(lastDeployerFeeScaleChangeTime="invalid")],
    ],
)
def test_rejects_malformed_registry(response: object) -> None:
    with pytest.raises(ValueError):
        parse_perp_dexs(response)


def test_cli_collects_and_loads_separate_dated_snapshot(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    response = [None, builder(oracleUpdater=None)]
    requests = []

    def endpoint(request: Request, *, timeout: int) -> io.BytesIO:
        requests.append(request)
        return io.BytesIO(json.dumps(response).encode())

    monkeypatch.setattr(data, "urlopen", endpoint)
    monkeypatch.setattr(public_http, "_state_path", lambda: tmp_path / "pacing.json")
    path = tmp_path / "registry.json"
    started = datetime.now(UTC).date()
    assert main(["fetch-perp-dexs", "--output", str(path)]) == 0
    assert len(requests) == 1
    assert requests[0].full_url == data.ENDPOINTS["mainnet"]
    assert requests[0].data == b'{"type": "perpDexs"}'
    assert requests[0].get_method() == "POST"

    snapshot = load_perp_dexs(path)
    assert started <= snapshot.source_date <= datetime.now(UTC).date()
    assert snapshot.dexs[1].oracle_writers == {UPDATER, DELEGATE}
    assert json.loads(path.read_text())["perpDexs"] == response

    original = path.read_bytes()
    with pytest.raises(FileExistsError):
        main(["fetch-perp-dexs", "--output", str(path)])
    assert path.read_bytes() == original

    invalid_path = tmp_path / "invalid.json"
    response.append(builder(extra=True))
    with pytest.raises(ValueError):
        main(["fetch-perp-dexs", "--output", str(invalid_path)])
    assert not invalid_path.exists()
    assert len(requests) == 2

    invalid_path.write_text(json.dumps({**json.loads(original), "unknown": 1}))
    with pytest.raises(ValueError):
        load_perp_dexs(invalid_path)
