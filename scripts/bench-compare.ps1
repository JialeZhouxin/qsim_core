$ErrorActionPreference = "Continue"
$rounds = 5
$sizes = "12,16"
$repeats = 5

$optDir = "benchmark-results/optimized"
$origDir = "benchmark-results/original"
New-Item -Force -ItemType Directory $optDir | Out-Null
New-Item -Force -ItemType Directory $origDir | Out-Null

# --- Run optimized version (current working tree) ---
Write-Host "=== Running OPTIMIZED version ($rounds rounds) ==="
for ($i = 1; $i -le $rounds; $i++) {
    $csv = "$optDir/run$i.csv"
    Write-Host "[OPT] round $i / $rounds"
    $proc = Start-Process -FilePath "cargo" -ArgumentList "run","--release","--example","bench","--","--repeats","$repeats","--sizes","$sizes","--csv","$csv" -Wait -NoNewWindow -PassThru
    if ($proc.ExitCode -ne 0) {
        Write-Host "ERROR: cargo exited with code $($proc.ExitCode)"
        exit 1
    }
    Write-Host "  -> $csv"
}

# --- Stash and run original ---
Write-Host "`n=== Stashing optimized changes ==="
git stash push -m "bench-compare" -- src/state.rs

Write-Host "=== Running ORIGINAL version ($rounds rounds) ==="
for ($i = 1; $i -le $rounds; $i++) {
    $csv = "$origDir/run$i.csv"
    Write-Host "[ORIG] round $i / $rounds"
    $proc = Start-Process -FilePath "cargo" -ArgumentList "run","--release","--example","bench","--","--repeats","$repeats","--sizes","$sizes","--csv","$csv" -Wait -NoNewWindow -PassThru
    if ($proc.ExitCode -ne 0) {
        Write-Host "ERROR: cargo exited with code $($proc.ExitCode)"
        git stash pop
        exit 1
    }
    Write-Host "  -> $csv"
}

# --- Restore ---
Write-Host "`n=== Restoring optimized changes ==="
git stash pop

# --- Parse and compare ---
Write-Host "`n=== COMPARISON (median_ms averages across $rounds rounds) ==="

$optFiles = Get-ChildItem "$optDir/run*.csv"
$origFiles = Get-ChildItem "$origDir/run*.csv"

function Read-BenchCSVs($files) {
    $data = @{}
    foreach ($f in $files) {
        $lines = Get-Content $f.FullName
        $header = $lines[0] -split ','
        $benchIdx = [Array]::IndexOf($header, "benchmark")
        $qubitsIdx = [Array]::IndexOf($header, "qubits")
        $medianIdx = [Array]::IndexOf($header, "median_ms")
        for ($i = 1; $i -lt $lines.Count; $i++) {
            $cols = $lines[$i] -split ','
            $key = "$($cols[$benchIdx])_$($cols[$qubitsIdx])"
            $val = [double]$cols[$medianIdx]
            if (-not $data.ContainsKey($key)) { $data[$key] = @() }
            $data[$key] += $val
        }
    }
    return $data
}

$optData = Read-BenchCSVs $optFiles
$origData = Read-BenchCSVs $origFiles

Write-Host ("{0,-22} {1,>3} {2,>10} {3,>10} {4,>8} {5,>10} {6,>10}" -f `
    "benchmark", "qb", "orig_avg", "opt_avg", "delta%", "orig_std", "opt_std")

$keys = $optData.Keys | Sort-Object
foreach ($key in $keys) {
    $origVals = $origData[$key]
    $optVals = $optData[$key]
    $origAvg = ($origVals | Measure-Object -Average).Average
    $optAvg = ($optVals | Measure-Object -Average).Average
    $origStd = [Math]::Sqrt(($origVals | ForEach-Object { ($_ - $origAvg) * ($_ - $origAvg) } | Measure-Object -Average).Average)
    $optStd = [Math]::Sqrt(($optVals | ForEach-Object { ($_ - $optAvg) * ($_ - $optAvg) } | Measure-Object -Average).Average)
    if ($origAvg -ne 0) {
        $delta = (($optAvg - $origAvg) / $origAvg) * 100.0
    } else {
        $delta = 0
    }
    $parts = $key -split '_'
    $qb = $parts[-1]
    $bench = ($parts[0..($parts.Count-2)] -join '_')
    Write-Host ("{0,-22} {1,3} {2,10:0.000} {3,10:0.000} {4,7:+#0.0;-#0.0}% {5,10:0.000} {6,10:0.000}" -f `
        $bench, $qb, $origAvg, $optAvg, $delta, $origStd, $optStd)
}

Write-Host "`nDone. CSVs in benchmark-results/{optimized,original}/"
