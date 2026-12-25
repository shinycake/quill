# Set the runner's resolution and scale, and print what is in effect.
param([int]$Width = 0, [int]$Height = 0, [int]$Scale = 0)
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Disp {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  public struct DEVMODE {
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string dmDeviceName;
    public ushort dmSpecVersion, dmDriverVersion, dmSize, dmDriverExtra;
    public uint dmFields;
    public int x, y; public uint orientation, fixedOutput;
    public short color, duplex, yres, ttoption, collate;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string dmFormName;
    public ushort logPixels;
    public uint bits, width, height, flags, frequency, icmMethod, icmIntent, media, dither, r1, r2, pw, ph;
  }
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern bool EnumDisplaySettings(string dev, int mode, ref DEVMODE dm);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int ChangeDisplaySettings(ref DEVMODE dm, int flags);
  [DllImport("user32.dll")] static extern int GetDisplayConfigBufferSizes(uint flags, out uint paths, out uint modes);
  [DllImport("user32.dll")] static extern int QueryDisplayConfig(uint flags, ref uint paths, byte[] p, ref uint modes, byte[] m, IntPtr top);
  [DllImport("user32.dll")] static extern int DisplayConfigGetDeviceInfo(byte[] packet);
  [DllImport("user32.dll")] static extern int DisplayConfigSetDeviceInfo(byte[] packet);
  static readonly int[] Steps = { 100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500 };
  static byte[] Packet(byte[] path, int type, int size) {
    var p = new byte[size];
    BitConverter.GetBytes(type).CopyTo(p, 0);
    BitConverter.GetBytes(size).CopyTo(p, 4);
    Array.Copy(path, 0, p, 8, 12);
    return p;
  }
  public static string Scale(int wanted) {
    uint np, nm;
    int e = GetDisplayConfigBufferSizes(2, out np, out nm);
    if (e != 0) return "buffer sizes error " + e;
    var paths = new byte[np * 72]; var modes = new byte[nm * 64];
    e = QueryDisplayConfig(2, ref np, paths, ref nm, modes, IntPtr.Zero);
    if (e != 0) return "query error " + e;
    var get = Packet(paths, -3, 32);
    e = DisplayConfigGetDeviceInfo(get);
    if (e != 0) return "get scale error " + e;
    int min = BitConverter.ToInt32(get, 20), cur = BitConverter.ToInt32(get, 24), max = BitConverter.ToInt32(get, 28);
    int recommended = -min;
    string now = "recommended " + Steps[recommended] + "%, current " + Steps[recommended + cur] + "%, max " + Steps[recommended + max] + "%";
    if (wanted == 0) return now;
    var set = Packet(paths, -4, 24);
    BitConverter.GetBytes(Array.IndexOf(Steps, wanted) - recommended).CopyTo(set, 20);
    e = DisplayConfigSetDeviceInfo(set);
    return now + "; set " + wanted + "% -> " + e;
  }
}
'@
if ($Width) {
  $dm = New-Object Disp+DEVMODE
  $dm.dmSize = [System.Runtime.InteropServices.Marshal]::SizeOf($dm)
  [void][Disp]::EnumDisplaySettings($null, -1, [ref]$dm)
  $dm.width = $Width; $dm.height = $Height; $dm.dmFields = 0x180000
  Write-Host "resolution ${Width}x${Height}: $([Disp]::ChangeDisplaySettings([ref]$dm, 0))"
  Start-Sleep 3
}
if ($Scale) { Write-Host "scale: $([Disp]::Scale($Scale))"; Start-Sleep 3 }
$dm = New-Object Disp+DEVMODE
$dm.dmSize = [System.Runtime.InteropServices.Marshal]::SizeOf($dm)
[void][Disp]::EnumDisplaySettings($null, -1, [ref]$dm)
Write-Host "now: $($dm.width)x$($dm.height), $([Disp]::Scale(0))"
