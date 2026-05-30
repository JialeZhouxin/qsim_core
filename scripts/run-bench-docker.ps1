param(
    [string]$Image = "qsim-core-bench:local",
    [string]$Sizes = "12,16,20",
    [int]$Depth = 20,
    [int]$MicroDepth = 20,
    [int]$Repeats = 20,
    [int]$Warmup = 2,
    [int]$Rounds = 1,
    [string]$OutputDir = "",
    [string]$Only = "",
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
if ($Rounds -le 0) {
    throw "-Rounds must be greater than zero."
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
if ($Only) {
    $benchArgs += @("--only", $Only)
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
} | tee benchmark-results/environment__ROUND__.txt
cargo build --release --example bench
cargo run --release --example bench -- __BENCH_ARGS__ --csv benchmark-results/rust__ROUND__.csv
python benchmarks/python_baseline.py __BENCH_ARGS__ --csv benchmark-results/numpy__ROUND__.csv
'@

if ($Rounds -eq 1) {
    $containerCommand = $containerCommandTemplate.Replace("__BENCH_ARGS__", $benchArgLine).Replace("__ROUND__", "").Replace("`r`n", "`n")
    $runnerPath = Join-Path $ResultsDir "run-in-docker.sh"
    [System.IO.File]::WriteAllText($runnerPath, $containerCommand, [System.Text.UTF8Encoding]::new($false))

    docker run --rm --cpus=4 --memory=8g `
        -v "${ResultsDir}:/workspace/benchmark-results" `
        -v "${RepoRoot}/src:/workspace/src" `
        -v "${RepoRoot}/examples:/workspace/examples" `
        -v "${RepoRoot}/Cargo.toml:/workspace/Cargo.toml" `
        -v "${RepoRoot}/Cargo.lock:/workspace/Cargo.lock" `
        $Image bash /workspace/benchmark-results/run-in-docker.sh
} else {
    $outDir = if ($OutputDir) { $OutputDir } else { Join-Path $ResultsDir "docker-rounds" }
    New-Item -ItemType Directory -Force -Path $outDir | Out-Null

    for ($r = 1; $r -le $Rounds; $r++) {
        $roundSuffix = "-run${r}"
        $containerCommand = $containerCommandTemplate.Replace("__BENCH_ARGS__", $benchArgLine).Replace("__ROUND__", $roundSuffix).Replace("`r`n", "`n")
        $runnerPath = Join-Path $outDir "run-in-docker${roundSuffix}.sh"
        [System.IO.File]::WriteAllText($runnerPath, $containerCommand, [System.Text.UTF8Encoding]::new($false))

        docker run --rm --cpus=4 --memory=8g `
            -v "${outDir}:/workspace/benchmark-results" `
            -v "${RepoRoot}/src:/workspace/src" `
            -v "${RepoRoot}/examples:/workspace/examples" `
            -v "${RepoRoot}/Cargo.toml:/workspace/Cargo.toml" `
            -v "${RepoRoot}/Cargo.lock:/workspace/Cargo.lock" `
            $Image bash /workspace/benchmark-results/run-in-docker${roundSuffix}.sh
    }
}
