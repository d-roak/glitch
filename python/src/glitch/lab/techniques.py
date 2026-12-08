"""Explicit, immutable technique specifications for offline research."""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from decimal import Decimal
from types import MappingProxyType
from typing import ClassVar, Literal

from .protocols import Layer

type LabelSource = Literal["settlement", "hyperliquid_proxy", "synthetic"]
type ProbabilityStage = Literal["source", "combine", "calibrate", "bounds"]
type Param = str | int | bool | Decimal

_PARAMETER_TYPES: Mapping[str, type[Param]] = MappingProxyType(
    {"string": str, "integer": int, "boolean": bool, "decimal": Decimal}
)


@dataclass(frozen=True, slots=True)
class ObjectSpec:
    """A closed object with required scalar fields and no default values."""

    fields: Mapping[str, str]

    def __post_init__(self) -> None:
        fields = dict(self.fields)
        for name, kind in fields.items():
            if not isinstance(name, str) or not name:
                raise ValueError("parameter names must be nonempty strings")
            if not isinstance(kind, str) or kind not in _PARAMETER_TYPES:
                raise ValueError(f"unsupported parameter type for {name}")
        object.__setattr__(self, "fields", MappingProxyType(fields))

    @classmethod
    def from_mapping(cls, fields: Mapping[str, object]) -> ObjectSpec:
        def parameter_type(value: object) -> str:
            if not isinstance(value, str):
                raise ValueError("unsupported parameter type")
            return value

        return cls({name: parameter_type(kind) for name, kind in fields.items()})

    def validate(self, values: Mapping[str, object]) -> Mapping[str, Param]:
        if values.keys() != self.fields.keys():
            raise ValueError("parameters must contain exactly the required fields")
        validated: dict[str, Param] = {}
        for name, kind in self.fields.items():
            value = values[name]
            expected = _PARAMETER_TYPES[kind]
            if not isinstance(value, (str, int, bool, Decimal)) or type(value) is not expected:
                raise ValueError(f"parameter {name} must be {kind}")
            if isinstance(value, Decimal) and not value.is_finite():
                raise ValueError(f"parameter {name} must be finite")
            validated[name] = value
        return MappingProxyType(validated)


@dataclass(frozen=True, slots=True)
class DataNeeds:
    instruments: tuple[str, ...]
    intervals: tuple[str, ...]
    history_length: int
    book: bool
    trades: bool
    ticks: bool


@dataclass(frozen=True, slots=True)
class TechniqueSpec:
    technique_id: str
    version: int
    layer: Layer
    params: ObjectSpec
    needs: DataNeeds
    exclusive_group: str | None
    correlated_group: str | None
    stage: ProbabilityStage | None
    label_source: LabelSource
    issue: str | None


@dataclass(frozen=True, slots=True)
class RunIdentity:
    technique_id: str
    version: int
    study_label_source: LabelSource
    technique_label_source: LabelSource
    live_eligible: ClassVar[Literal[False]] = False


class TechniqueRegistry:
    def __init__(self, specs: Sequence[TechniqueSpec]) -> None:
        indexed: dict[str, TechniqueSpec] = {}
        for spec in specs:
            if not spec.technique_id or type(spec.version) is not int or spec.version < 1:
                raise ValueError("technique id and positive version are required")
            if spec.technique_id in indexed:
                raise ValueError(f"duplicate technique id: {spec.technique_id}")
            indexed[spec.technique_id] = spec
        self._specs: Mapping[str, TechniqueSpec] = MappingProxyType(indexed)

    def get(self, technique_id: str, version: int) -> TechniqueSpec:
        spec = self._specs[technique_id]
        if spec.version != version:
            raise ValueError(f"unknown version {version} of {technique_id}")
        return spec

    def run_identity(self, technique_id: str, version: int, study_label_source: LabelSource) -> RunIdentity:
        spec = self.get(technique_id, version)
        return RunIdentity(spec.technique_id, spec.version, study_label_source, spec.label_source)


# Populate this table as techniques adopt the point-in-time interface.
TECHNIQUES: tuple[TechniqueSpec, ...] = ()
REGISTRY = TechniqueRegistry(TECHNIQUES)
