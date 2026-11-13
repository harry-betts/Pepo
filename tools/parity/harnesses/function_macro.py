"""Macro argument substitution: vanilla StringTemplate/MacroFunction vs Pumpkin's runtime expander."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "function_macro"
AREA = "datapack function macro SNBT substitution"
ORACLE = "MacroFormatOracle"
PROBE = "function_macro"


def corpus():
    cases = [
        ("value", "$say $(value)", "5"),
        ("value", "$say $(value)", "-3b"),
        ("value", "$say $(value)", "12s"),
        ("value", "$say $(value)", "1234567890123L"),
        ("value", "$say $(value)", "0.1f"),
        ("value", "$say $(value)", "-0.0f"),
        ("value", "$say $(value)", "-0.1f"),
        ("value", "$say $(value)", "1.2345678901234567d"),
        ("value", "$say $(value)", "0.0000000000000001d"),
        ("value", "$say $(value)", '"hello world"'),
        ("value", "$say $(value)", '{plain:1,"key with spaces":"quoted \\\"text\\\""}'),
        ("value", "$say $(value)", '{true:1,FALSE:2,"a\\\\b":"line\\nfeed"}'),
        ("value", "$say $(value)", '["word", "two words"]'),
        ("value", "$say $(value)", "[B; 1b, -2b]"),
        ("value", "$say $(value)", "[I; 1, -2]"),
        ("value", "$say $(value)", "[L; 1L, -2L]"),
        ("value", "$say $(value)-$(value)", "1234567890123456.0d"),
        ("none", "$say $(value)", "-"),
        ("empty", "$say $(value)", "-"),
    ]
    yield from ("\t".join(case) for case in cases)
