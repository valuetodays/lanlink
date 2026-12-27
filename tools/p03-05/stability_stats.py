"""Shared nearest-rank summaries. Input values are monotonic durations in seconds."""
import math


def summary(samples):
    values = sorted(samples)
    if not values or not all(math.isfinite(t) and t >= 0 for t in values):
        raise ValueError("invalid duration samples")

    def ms(percent):
        return round(1000 * values[(percent * len(values) - 1) // 100], 3)

    return dict(count=len(values), p50_ms=ms(50), p95_ms=ms(95), max_ms=ms(100))


def overlap(ranges):
    if not ranges or any(first < 1 or last < first for first, last in ranges):
        raise ValueError("invalid event range")
    return max(0, min(last for _, last in ranges) - max(first for first, _ in ranges) + 1)
