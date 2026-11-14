"""Random-source parity excluding Gaussian sampling, isolated from its known 1-ulp difference."""
from random_sources import corpus as source_corpus

NAME = "random_sources_nongaussian"
AREA = "pumpkin-util random sources (all non-Gaussian operations)"
ORACLE = "RandomOracle"
PROBE = "random"


def corpus():
    for line in source_corpus():
        parts = line.split()
        operations = [op for op in parts[2:] if op != "g"]
        if operations:
            yield " ".join(parts[:2] + operations)
