# Run after hiding Pulse. Only count this build and its WebView2 descendants.
param([ValidateRange(1,3600)][int]$Seconds = 30,
      [string]$Executable = (Join-Path $PSScriptRoot '../src-tauri/target/release/pulse.exe'))
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path $Executable).Path
$root = Get-Process -Name ([IO.Path]::GetFileNameWithoutExtension($exe)) -ErrorAction SilentlyContinue | Where-Object Path -eq $exe
if (@($root).Count -ne 1) { throw "Expected one running instance of $exe." }

function Get-PulseSample {
    $tree = Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'"
    $ids = @($root.Id)
    do {
        $children = @($tree | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids })
        $ids += @($children | ForEach-Object ProcessId)
    } while ($children.Count)
    $all = Get-Process -Id $ids -ErrorAction SilentlyContinue
    [pscustomobject]@{
        Pids = ($all.Id | Sort-Object) -join ','
        WebViews = $ids.Count - 1
        WorkingSetMiB = [math]::Round(($all | Measure-Object WorkingSet64 -Sum).Sum / 1MB, 2)
        PrivateMiB = [math]::Round(($all | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB, 2)
        CpuSeconds = ($all | Measure-Object CPU -Sum).Sum
    }
}

$before = Get-PulseSample
Start-Sleep -Seconds $Seconds
$after = Get-PulseSample
$before
$after
if ($after.Pids -ne $before.Pids) {
    Write-Warning 'Process set changed. Repeat when the UI has fully closed.'
} else {
    Write-Output "CPU seconds used over $Seconds seconds: $($after.CpuSeconds - $before.CpuSeconds)"
}
