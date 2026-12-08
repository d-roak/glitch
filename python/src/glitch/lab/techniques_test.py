from dataclasses import replace
from decimal import Decimal

import pytest

from glitch.lab.techniques import DataNeeds, ObjectSpec, TechniqueRegistry, TechniqueSpec


def test_registry_rejects_duplicate_ids_across_versions_and_layers() -> None:
    spec = proxy_spec()
    for duplicate in (spec, replace(spec, version=2), replace(spec, layer="filter")):
        with pytest.raises(ValueError, match="duplicate technique id"):
            TechniqueRegistry((spec, duplicate))


def test_parameter_schema_requires_each_known_field_and_rejects_defaults() -> None:
    schema = proxy_spec().params
    assert schema.validate({"threshold": Decimal("0.12")}) == {"threshold": Decimal("0.12")}
    for invalid in ({}, {"threshold": Decimal("0.12"), "extra": 0}, {"threshold": 0.12}):
        with pytest.raises(ValueError):
            schema.validate(invalid)
    with pytest.raises(ValueError, match="unsupported parameter type"):
        ObjectSpec.from_mapping({"threshold": {"type": "decimal", "default": "0.12"}})


def test_settlement_run_record_keeps_proxy_label() -> None:
    registry = TechniqueRegistry((proxy_spec(),))
    record = registry.run_identity("proxy_fixture", 1, "settlement")
    assert record.study_label_source == "settlement"
    assert record.technique_label_source == "hyperliquid_proxy"
    assert record.live_eligible is False
    with pytest.raises(ValueError, match="version"):
        registry.run_identity("proxy_fixture", 2, "settlement")


def proxy_spec() -> TechniqueSpec:
    return TechniqueSpec(
        technique_id="proxy_fixture",
        version=1,
        layer="signal",
        params=ObjectSpec.from_mapping({"threshold": "decimal"}),
        needs=DataNeeds(("BTC",), ("1h",), 1, False, False, False),
        exclusive_group=None,
        correlated_group=None,
        stage="source",
        label_source="hyperliquid_proxy",
        issue=None,
    )
