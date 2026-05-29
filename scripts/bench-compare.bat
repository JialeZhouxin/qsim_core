@echo off
setlocal enabledelayedexpansion

set ROUNDS=3
set SIZES=12,16
set REPEATS=5
set OPTDIR=benchmark-results\optimized
set ORIGDIR=benchmark-results\original

mkdir "%OPTDIR%" 2>nul
mkdir "%ORIGDIR%" 2>nul

echo === OPTIMIZED (%ROUNDS% rounds) ===
for /l %%i in (1,1,%ROUNDS%) do (
    echo [OPT] round %%i
    cargo run --release --example bench -- --repeats %REPEATS% --sizes %SIZES% --csv %OPTDIR%\run%%i.csv
    if errorlevel 1 exit /b 1
)

echo.
echo === Stashing optimized changes ===
git stash push -m "bench-compare" -- src/state.rs
if errorlevel 1 exit /b 1

echo === ORIGINAL (%ROUNDS% rounds) ===
for /l %%i in (1,1,%ROUNDS%) do (
    echo [ORIG] round %%i
    cargo run --release --example bench -- --repeats %REPEATS% --sizes %SIZES% --csv %ORIGDIR%\run%%i.csv
    if errorlevel 1 exit /b 1
)

echo.
echo === Restoring optimized changes ===
git stash pop

echo.
echo === Parsing results ===
powershell -ExecutionPolicy Bypass -Command ^
  "$optDir='%OPTDIR%'; $origDir='%ORIGDIR%';" ^
  "function Read-CSVs($dir) { $d=@{}; Get-ChildItem \"$dir/run*.csv\" | ForEach-Object { $l=Get-Content $_.FullName; $h=$l[0]-split','; $bi=[Array]::IndexOf($h,'benchmark'); $qi=[Array]::IndexOf($h,'qubits'); $mi=[Array]::IndexOf($h,'median_ms'); for($i=1;$i-lt$l.Count;$i++){$c=$l[$i]-split',';$k=\"$($c[$bi])_$($c[$qi])\";if(!$d[$k]){$d[$k]=@()}$d[$k]+=[double]$c[$mi]}}; return $d };" ^
  "$opt=Read-CSVs $optDir; $orig=Read-CSVs $origDir;" ^
  "Write-Host ('{0,-22} {1,3} {2,10} {3,10} {4,8} {5,10} {6,10}' -f 'benchmark','qb','orig_avg','opt_avg','delta%','orig_std','opt_std');" ^
  "foreach($k in ($opt.Keys|Sort-Object)){" ^
  "  $oa=($orig[$k]|Measure-Object -Average).Average; $na=($opt[$k]|Measure-Object -Average).Average;" ^
  "  $os=[Math]::Sqrt(($orig[$k]|ForEach-Object{($_-$oa)*($_-$oa)}|Measure-Object -Average).Average);" ^
  "  $ns=[Math]::Sqrt(($opt[$k]|ForEach-Object{($_-$na)*($_-$na)}|Measure-Object -Average).Average);" ^
  "  $d=if($oa){($na-$oa)/$oa*100.0}else{0};" ^
  "  $p=$k-split'_'; $qb=$p[-1]; $bench=($p[0..($p.Count-2)]-join'_');" ^
  "  Write-Host ('{0,-22} {1,3} {2,10:f3} {3,10:f3} {4,7:+0.0;-0.0}%% {5,10:f3} {6,10:f3}' -f $bench,$qb,$oa,$na,$d,$os,$ns)" ^
  "}"

echo Done.
