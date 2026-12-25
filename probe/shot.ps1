param([string]$Name)
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type 'using System.Runtime.InteropServices; public static class A { [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(System.IntPtr v); }'
[void][A]::SetProcessDpiAwarenessContext([IntPtr](-4))
$b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$img = New-Object System.Drawing.Bitmap $b.Width, $b.Height
$g = [System.Drawing.Graphics]::FromImage($img)
$g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
$img.Save("$env:SHOTS/$Name.png")
