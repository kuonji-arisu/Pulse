param([int]$Cold=5,[int]$Warm=100,[int]$Rebuild=3,[int]$Cards=2,[ValidateRange(1,86400)][int]$IdleSeconds=30)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$exe=(Resolve-Path "$PSScriptRoot/../src-tauri/target/release/pulse-bench.exe").Path
if(Get-Process pulse-bench -ErrorAction SilentlyContinue){throw 'Close the previous benchmark first.'}
$root=$null
$rows=[Collections.Generic.List[object]]::new()
function Open-BenchmarkPanel($kind){
    $buttons=@()
    $close=$null
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $launcher=Start-Process $exe -WindowStyle Hidden -PassThru
    if($kind -eq 'cold'){$script:root=$launcher}
    do{
        $root.Refresh()
        if($root.HasExited){throw 'Benchmark exited. Check the isolated app identifier.'}
        if($root.MainWindowTitle -eq "Pulse"){
            $panel=[System.Windows.Automation.AutomationElement]::FromHandle($root.MainWindowHandle)
            $items=$panel.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
            $buttons=@($items | Where-Object {$_.Current.Name -like '查看 * 详情' -and $_.Current.IsEnabled -and !$_.Current.IsOffscreen})
            $close=$items | Where-Object {$_.Current.Name -eq '收起到托盘' -and $_.Current.IsEnabled}|Select-Object -First 1
            if($buttons.Count -ge $Cards -and $close){
                $script:hide=$close.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
                $rows.Add([pscustomobject]@{Kind=$kind;Ms=$clock.Elapsed.TotalMilliseconds})
                return
            }
        }
        Start-Sleep -Milliseconds 5
    }while($clock.Elapsed.TotalSeconds -lt 10)
    $visible = @($buttons).Count
    throw "Panel not ready ($kind), title = [$($root.MainWindowTitle)], cards = $visible/$Cards, hide control = $([bool]$close)"
}
function Hide-BenchmarkPanel {
    $hide.Invoke()
    for($i=0;$i -lt 100;$i++){
        Start-Sleep -Milliseconds 10
        $root.Refresh()
        if($root.MainWindowTitle -ne "Pulse"){return}
    }
    throw 'Panel still visible'
}
function Stop-BenchmarkProcess {
    if($root -and !$root.HasExited -and $root.Path -eq $exe){$root.Kill();$root.WaitForExit()}
}
function Measure-BenchmarkTree($label) {
    $tree=Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'"
    $ids=@($root.Id)
    do{
        $children=@($tree|Where-Object {$_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids})
        $ids+=@($children|ForEach-Object ProcessId)
    }while($children.Count)
    $all=Get-Process -Id $ids -ErrorAction SilentlyContinue
    $root.Refresh()
    "$label WebView=$($ids.Count-1) PrivateMiB=$([math]::Round(($all|Measure-Object PrivateMemorySize64 -Sum).Sum/1MB,2)) WS=$([math]::Round(($all|Measure-Object WorkingSet64 -Sum).Sum/1MB,2)) handles=$($root.HandleCount) threads=$($root.Threads.Count) CPU=$($root.CPU)"
}
try{
    for($i=1;$i -le $Cold;$i++){
        Open-BenchmarkPanel cold
        if($i -lt $Cold){Stop-BenchmarkProcess;Start-Sleep -Milliseconds 1200}
    }
    Start-Sleep -Seconds 1
    Measure-BenchmarkTree 'open'
    Hide-BenchmarkPanel
    for($i=1;$i -le $Warm;$i++){
        Open-BenchmarkPanel warm
        if($i%25 -eq 0){Measure-BenchmarkTree "warm-$i"}
        Hide-BenchmarkPanel
    }
    for($i=1;$i -le $Rebuild;$i++){
        Start-Sleep -Seconds 34
        Measure-BenchmarkTree "hidden-$i"
        if(Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe' AND ParentProcessId=$($root.Id)"){throw 'WebView still present'}
        if($i -eq 1){
            $start=$root.CPU
            Start-Sleep -Seconds $IdleSeconds
            $root.Refresh()
            "idle CPU seconds over ${IdleSeconds}s = $($root.CPU-$start)"
            Measure-BenchmarkTree 'idle'
        }
        Open-BenchmarkPanel rebuild
        Hide-BenchmarkPanel
    }
}finally{
    Stop-BenchmarkProcess
    $rows|Export-Csv "$PSScriptRoot/../src-tauri/target/timings.csv"
    $rows|Group-Object Kind|ForEach-Object {
        $a=@($_.Group.Ms|Sort-Object)
        $n=$a.Count
        "$($_.Name) n=$n median=$(($a[[Math]::Floor(($n-1)/2)]+$a[[Math]::Floor($n/2)])/2) P95=$($a[[Math]::Ceiling($n*0.95)-1])"
    }
}
