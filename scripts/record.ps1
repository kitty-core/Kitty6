# Records the screen a run is on, encoded on the NVIDIA card (ffmpeg's Desktop Duplication grab and NVENC), so the
# recording costs the game almost no CPU. What reaches the screen is recorded, frame generation's frames included.
#
#   .\scripts\record.ps1 -Seconds 120 -Name boat-fg          two minutes into %LOCALAPPDATA%\victory\footage\boat-fg.mp4
#   .\scripts\record.ps1 -Seconds 60 -Fps 120 -Monitor 1     the second monitor, at 120 frames a second
#   .\scripts\record.ps1 -WaitForGame -After 300 -Seconds 90 starts 300 s after the game's window appears
#
# ffmpeg: K6_FFMPEG, else ffmpeg on the PATH (a build with ddagrab and h264/hevc_nvenc, e.g. gyan.dev's full build).
param(
    [int]$Seconds = 60,
    [string]$Name = '',
    [int]$Fps = 60,
    [int]$Monitor = 0,
    [ValidateSet('hevc', 'h264', 'av1')][string]$Codec = 'hevc',
    [int]$Quality = 23,
    [switch]$WaitForGame,
    [int]$After = 0
)
$ffmpeg = if ($env:K6_FFMPEG) { $env:K6_FFMPEG } else { (Get-Command ffmpeg -ErrorAction SilentlyContinue).Source }
if (-not $ffmpeg -or -not (Test-Path $ffmpeg)) { Write-Host 'No ffmpeg: set K6_FFMPEG to ffmpeg.exe, or put it on the PATH.'; return }
$out = Join-Path $env:LOCALAPPDATA 'victory\footage'; New-Item -ItemType Directory -Force $out | Out-Null
if (-not $Name) { $Name = 'k6-{0:yyyyMMdd-HHmmss}' -f (Get-Date) }
$file = Join-Path $out "$Name.mp4"
if ($WaitForGame) {
    Write-Host 'Waiting for the game''s window...'
    while (-not (Get-Process victory -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 })) { Start-Sleep 2 }
}
if ($After -gt 0) { Start-Sleep $After }
Write-Host "Recording $Seconds s of monitor $Monitor at $Fps fps to $file"
# The grab stays on the card (d3d11 frames) up to the encoder; constant quality, no audio.
& $ffmpeg -hide_banner -loglevel warning -y `
    -filter_complex "ddagrab=output_idx=$($Monitor):framerate=$($Fps):draw_mouse=0,hwdownload,format=bgra" `
    -t $Seconds -c:v "$($Codec)_nvenc" -preset p5 -rc vbr -cq $Quality -b:v 0 -pix_fmt yuv420p `
    -tag:v $(if ($Codec -eq 'hevc') { 'hvc1' } else { 'avc1' }) -movflags +faststart $file
if (Test-Path $file) { Write-Host ("Footage: {0} ({1:N0} MB)" -f $file, ((Get-Item $file).Length / 1MB)) }
