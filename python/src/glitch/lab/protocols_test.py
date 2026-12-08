from decimal import Decimal

import pytest

from glitch.lab.protocols import Forecast


def test_forecast_requires_one_representation() -> None:
    with pytest.raises(ValueError):
        Forecast(10, "BTC", 1, Decimal("0.5"), None, {})
    with pytest.raises(ValueError):
        Forecast(10, "BTC", None, None, None, {})
    with pytest.raises(ValueError):
        Forecast(10, "BTC", None, Decimal("0.5"), Decimal("0.6"), {})
    with pytest.raises(ValueError):
        Forecast(10, "BTC", True, None, None, {})


def test_forecast_preserves_exact_probability_and_provenance() -> None:
    metadata = {"label_source": "hyperliquid_proxy"}
    probability = Decimal("0.5000000000000000000000000001")
    forecast = Forecast(10, "BTC", None, probability, Decimal("0.49"), metadata)
    metadata.clear()
    assert forecast.prob_up == probability
    assert forecast.meta["label_source"] == "hyperliquid_proxy"
