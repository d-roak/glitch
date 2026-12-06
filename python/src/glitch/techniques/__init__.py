"""Fixed hourly research techniques. The host supplies validated history."""

from types import MappingProxyType

from ._inputs import Batch as Batch
from .breakout import Breakout
from .funding import FundingCarry

TECHNIQUES: MappingProxyType[str, Breakout | FundingCarry] = MappingProxyType(
    {"breakout_24_12": Breakout(), "funding_carry_24": FundingCarry()}
)
