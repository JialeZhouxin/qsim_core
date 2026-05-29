param(
    [string]$Image = "qsim-core-bench:local",
    [string]$Sizes = "12,16,20",
    [int]$Depth = 20,
    [int]$MicroDepth = 20,
    [int]$Repeats = 20,
    [int]$Warmup = 2,
    [switch]$Heavy,
    [switch]$NoBuild
)

$ErrorActionPreference = "Stop"

if ($Repeats -le 0) {
    throw "-Repeats must be greater than zero."
}
if ($Warmup -lt 0) {
    throw "-Warmup must be greater than or equal to zero."
}

$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$ResultsDir = Join-Path $RepoRoot "benchmark-results"
New-Item -ItemType Directory -Force -Path $ResultsDir | Out-Null

if (-not $NoBuild) {
    docker build -f (Join-Path $RepoRoot "Dockerfile.bench") -t $Image $RepoRoot
}

$benchArgs = @(
    "--sizes", $Sizes,
    "--depth", "$Depth",
    "--micro-depth", "$MicroDepth",
    "--repeats", "$Repeats",
    "--warmup", "$Warmup"
)
if ($Heavy) {
    $benchArgs += "--heavy"
}

$benchArgLine = ($benchArgs | ForEach-Object {
    "'" + ($_ -replace "'", "'\''") + "'"
}) -join " "

$containerCommandTemplate = @'
set -eu
mkdir -p benchmark-results
{
  date -u +timestamp_utc=%Y-%m-%dT%H:%M:%SZ
  rustc --version | sed 's/^/rustc=/'
  cargo --version | sed 's/^/cargo=/'
  python --version 2>&1 | sed 's/^/python=/'
  python -c 'import numpy; print("numpy=" + numpy.__version__)'
  python -c 'import sys; print("sys_version=" + sys.version.replace("\n", " "))'
  echo "cpu_limit=$(cat /sys/fs/cgroup/cpu.max 2>/dev/null || true)"
  echo "memory_limit_bytes=$(cat /sys/fs/cgroup/memory.max 2>/dev/null || true)"
  echo "nproc=$(nproc)"
  echo 'bench_args=__BENCH_ARGS__'
  lscpu
} | tee benchmark-results/environment.txt
cargo run --release --example bench -- __BENCH_ARGS__ --csv benchmark-results/rust.csv
python benchmarks/python_baseline.py __BENCH_ARGS__ --csv benchmark-results/numpy.csv
'@

$containerCommand = $containerCommandTemplate.Replace("__BENCH_ARGS__", $benchArgLine).Replace("`r`n", "`n")
$runnerPath = Join-Path $ResultsDir "run-in-docker.sh"
[System.IO.File]::WriteAllText($runnerPath, $containerCommand, [System.Text.UTF8Encoding]::new($false))

docker run --rm --cpus=4 --memory=8g `
    -v "${ResultsDir}:/workspace/benchmark-results" `
    $Image bash /workspace/benchmark-results/run-in-docker.sh
