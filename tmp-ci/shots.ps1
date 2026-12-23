param([string]$Exe, [string]$Out)
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$env:QUILL_REDUCED_MOTION = '1'
$env:QUILL_DEMO_SHOW_TOAST = '1'
$env:QUILL_DEMO_WINDOW_SIZE = '1200x800'
$env:QUILL_DEMO_LINGER_MS = '6000'
$runs = @(
    @('chat', 'ready-reply', ''), @('panel', 'ready-reply', 'panel'), @('picker', 'ready-reply', 'picker'),
    @('toast', 'ready-reply', 'toast'), @('notification', 'ready-reply', 'notification'),
    @('window', 'ready-reply', 'window'), @('dialog', 'ready-group-edit-box', ''),
    @('story', 'ready-story-editor', '')
)
foreach ($theme in 'light', 'dark') {
    foreach ($run in $runs) {
        $name, $kind, $scene = $run
        $env:QUILL_DEMO_THEME = $theme
        $env:FLAG_SCENE = $scene
        $env:QUILL_DEMO_STORY_EDITOR = if ($name -eq 'story') { 'text' } else { '' }
        $env:QUILL_DEMO_CAPTURE_WINDOWS = if ($scene -in 'notification', 'window') { '1' } else { '' }
        $env:QUILL_DEMO_CAPTURE = Join-Path $Out "$name-$theme.png"
        $p = Start-Process -FilePath $Exe -ArgumentList @('--screenshot-demo', $kind, $Out) -PassThru -NoNewWindow
        if (-not $p.WaitForExit(120000)) { $p.Kill(); Write-Host "timeout $name $theme" }
    }
}
Get-ChildItem $Out
