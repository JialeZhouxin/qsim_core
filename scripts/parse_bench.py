import argparse
import csv
import math
from collections import defaultdict
from pathlib import Path


def read_csvs(path: Path) -> dict[str, list[float]]:
    data: dict[str, list[float]] = defaultdict(list)
    csv_paths = [path] if path.is_file() else sorted(path.glob("run*.csv"))
    if path.is_dir() and not csv_paths:
        csv_paths = sorted(path.glob("*.csv"))

    for csv_path in csv_paths:
        with csv_path.open(newline="") as f:
            reader = csv.DictReader(f)
            for row in reader:
                key = f"{row['benchmark']}_{row['qubits']}"
                data[key].append(float(row["median_ms"]))
    return dict(data)


def mean(values: list[float]) -> float:
    return sum(values) / len(values)


def stddev(values: list[float], avg: float) -> float:
    return math.sqrt(sum((value - avg) ** 2 for value in values) / len(values))


def split_key(key: str) -> tuple[str, str]:
    benchmark, qubits = key.rsplit("_", 1)
    return benchmark, qubits


def verdict(delta_ms: float, orig_std: float, opt_std: float, samples: int) -> str:
    pooled_se = math.sqrt((orig_std**2 + opt_std**2) / samples)
    if pooled_se > 0 and abs(delta_ms) <= 2 * pooled_se:
        return "NOISE"
    if delta_ms < 0:
        return "IMPROVED"
    if delta_ms > 0:
        return "REGRESSED"
    return "NOISE"


def main() -> None:
    parser = argparse.ArgumentParser(description="Compare benchmark CSV files or directories")
    parser.add_argument("--original", default="benchmark-results/original", type=Path)
    parser.add_argument("--optimized", default="benchmark-results/optimized", type=Path)
    args = parser.parse_args()

    original = read_csvs(args.original)
    optimized = read_csvs(args.optimized)
    keys = sorted(set(original) & set(optimized), key=split_key)

    if not keys:
        raise SystemExit("no matching benchmark rows found")

    print(
        f"{'benchmark':<22} {'qb':>3} {'orig_avg':>10} {'opt_avg':>10} "
        f"{'delta%':>8} {'orig_std':>10} {'opt_std':>10} {'verdict'}"
    )
    print("-" * 95)

    for key in keys:
        benchmark, qubits = split_key(key)
        orig_vals = original[key]
        opt_vals = optimized[key]
        samples = min(len(orig_vals), len(opt_vals))
        if samples == 0:
            continue

        orig_avg = mean(orig_vals)
        opt_avg = mean(opt_vals)
        orig_std = stddev(orig_vals, orig_avg)
        opt_std = stddev(opt_vals, opt_avg)
        delta_ms = opt_avg - orig_avg
        delta_pct = (delta_ms / orig_avg) * 100 if orig_avg else 0.0
        mark = verdict(delta_ms, orig_std, opt_std, samples)

        print(
            f"{benchmark:<22} {qubits:>3} {orig_avg:>10.3f} {opt_avg:>10.3f} "
            f"{delta_pct:>7.1f}% {orig_std:>10.3f} {opt_std:>10.3f}   {mark}"
        )


if __name__ == "__main__":
    main()
