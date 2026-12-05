param([int]$FromX, [int]$FromY, [int]$ToX, [int]$ToY, [switch]$Cancel)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class DragMouse {
 [StructLayout(LayoutKind.Sequential)] public struct Point { public int X; public int Y; }
 [DllImport("user32.dll")] public static extern bool GetCursorPos(out Point point);
 [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
 [DllImport("user32.dll")] public static extern void mouse_event(uint flags,uint dx,uint dy,uint data,UIntPtr extra);
 [DllImport("user32.dll")] public static extern void keybd_event(byte key,byte scan,uint flags,UIntPtr extra);
 [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(Point point);
 [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr hwnd,uint flags);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
}
'@
$previous = New-Object DragMouse+Point
[DragMouse]::GetCursorPos([ref]$previous) | Out-Null
try {
 $point = New-Object DragMouse+Point
 $point.X = $FromX; $point.Y = $FromY
 [DragMouse]::SetForegroundWindow([DragMouse]::GetAncestor([DragMouse]::WindowFromPoint($point),2)) | Out-Null
 [DragMouse]::SetCursorPos($FromX,$FromY) | Out-Null
 Start-Sleep -Milliseconds 150
 [DragMouse]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
 for ($step=1; $step -le 20; $step++) {
   [DragMouse]::SetCursorPos([int]($FromX+($ToX-$FromX)*$step/20),[int]($FromY+($ToY-$FromY)*$step/20)) | Out-Null
   Start-Sleep -Milliseconds 45
 }
 Start-Sleep -Milliseconds 500
 if ($Cancel) {
   [DragMouse]::keybd_event(27,0,0,[UIntPtr]::Zero)
   Start-Sleep -Milliseconds 150
   [DragMouse]::keybd_event(27,0,2,[UIntPtr]::Zero)
   Start-Sleep -Milliseconds 150
 }
} finally {
 [DragMouse]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
 Start-Sleep -Milliseconds 200
 [DragMouse]::SetCursorPos($previous.X,$previous.Y) | Out-Null
}
