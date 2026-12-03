from importlib.metadata import version as _distribution_version

from . import _native as _native

__version__ = _distribution_version("glitch")
