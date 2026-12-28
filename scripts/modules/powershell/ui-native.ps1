function Get-AcceptanceClipboardTextEvidence {
    param([Parameter(Mandatory)][AllowEmptyString()][string] $Text)

    $bytes = [Text.Encoding]::Unicode.GetBytes($Text)
    $sha256 = [Security.Cryptography.SHA256]::Create()
    try {
        $digest = $sha256.ComputeHash($bytes)
    }
    finally {
        $sha256.Dispose()
    }
    [ordered]@{
        utf16le_bytes = $bytes.Length
        sha256 = -join ($digest | ForEach-Object { $_.ToString('x2') })
    }
}
function Test-AcceptanceClipboardSnapshotOwned {
    param(
        [Parameter(Mandatory)][object] $Snapshot,
        [Parameter(Mandatory)][uint32] $ExpectedSequence,
        [Parameter(Mandatory)][AllowEmptyString()][string] $ExpectedText
    )

    if ($Snapshot.SequenceNumber -ne $ExpectedSequence -or
        -not [string]::Equals(
            [string]$Snapshot.UnicodeText,
            $ExpectedText,
            [StringComparison]::Ordinal
        )) {
        return $false
    }
    $formats = @($Snapshot.Formats)
    if ($formats.Count -eq 0 -or $formats -notcontains [uint32]13) {
        return $false
    }
    @($formats | Where-Object { $_ -notin @([uint32]1, [uint32]7, [uint32]13, [uint32]16) }).Count -eq 0
}
function Initialize-AcceptanceNative {
    if ('DarkReNamerVmAcceptanceNative' -as [type]) {
        return
    }
    Add-Type @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;

public static class DarkReNamerVmAcceptanceNative {
    private const int MaxHighContrastReads = 128;
    private static int highContrastReads;
    private static readonly IntPtr[] retainedSchemePointers = new IntPtr[MaxHighContrastReads];
    private delegate bool EnumWindowsCallback(IntPtr window, IntPtr parameter);

    public sealed class HighContrastSnapshot {
        public uint Flags { get; set; }
        public string Scheme { get; set; }
        public uint Window { get; set; }
        public uint WindowText { get; set; }
        public uint ButtonFace { get; set; }
        public uint ButtonText { get; set; }
        public uint Highlight { get; set; }
        public uint HighlightText { get; set; }
        public uint GrayText { get; set; }
        public uint HotLight { get; set; }
        public string ThemePath { get; set; }
        public string ThemeColor { get; set; }
        public string ThemeSize { get; set; }
    }

    public sealed class ClipboardSnapshot {
        public uint SequenceNumber { get; set; }
        public uint[] Formats { get; set; }
        public string UnicodeText { get; set; }
    }

    public sealed class WindowMeasurement {
        public long Handle;
        public long Owner;
        public uint ProcessId;
        public string ClassName;
        public string Title;
        public bool Visible;
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    public sealed class NativeMenuItemMeasurement {
        public int[] MenuPath;
        public int Position;
        public string ItemType;
        public int? CommandId;
        public uint StateFlags;
        public bool Enabled;
        public bool Checked;
    }

    public sealed class NativeMenuHighlightMeasurement {
        public int[] MenuPath;
        public int Position;
        public int? CommandId;
        public uint StateFlags;
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    public sealed class NativePopupMeasurement {
        public long Handle;
        public uint ProcessId;
        public string ClassName;
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    public sealed class PerformanceCommandDiagnostic {
        public uint CommandId { get; set; }
        public string ScenarioPhase { get; set; }
        public long? NativeReturn { get; set; }
        public long? MessageResult { get; set; }
        public int? ErrorCode { get; set; }
        public double? ElapsedMs { get; set; }
        public string Status { get; set; }
    }

    public sealed class FirstClearIdentity {
        public uint ProcessId { get; set; }
        public long CreationFileTime { get; set; }
        public long MainHandle { get; set; }
        public long ListHandle { get; set; }
        public uint MainThreadId { get; set; }
        public uint ListThreadId { get; set; }
        public string MainClass { get; set; }
        public string ListClass { get; set; }
        public long ListParent { get; set; }
        public int ListControlId { get; set; }
    }

    public sealed class FirstClearPoll {
        public string Status { get; set; }
        public int? RowCount { get; set; }
        public string CountStatus { get; set; }
        public int CountError { get; set; }
        public double CountElapsedMs { get; set; }
        public string ResponseStatus { get; set; }
        public int ResponseError { get; set; }
        public double ResponseElapsedMs { get; set; }
        public long CreationFileTime { get; set; }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeFileTime { public uint Low; public uint High; }

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetProcessTimes(IntPtr process, out NativeFileTime creation,
        out NativeFileTime exit, out NativeFileTime kernel, out NativeFileTime user);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern uint GetProcessId(IntPtr process);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern uint WaitForSingleObject(IntPtr handle, uint milliseconds);
    [DllImport("user32.dll")]
    private static extern IntPtr GetParent(IntPtr window);

    private static long ReadCreationFileTime(IntPtr process) {
        NativeFileTime creation, exit, kernel, user;
        if (!GetProcessTimes(process, out creation, out exit, out kernel, out user))
            throw new Win32Exception(Marshal.GetLastWin32Error(), "Cannot read retained process lifetime.");
        return checked((long)(((ulong)creation.High << 32) | creation.Low));
    }

    public static long[] ReadPerformanceLifetime(IntPtr process, uint expectedPid,
        long expectedCreationFileTime, bool terminal) {
        if (process == IntPtr.Zero || GetProcessId(process) != expectedPid)
            throw new InvalidOperationException("Performance retained process handle or PID differs.");
        uint state = WaitForSingleObject(process, 0);
        if (state != (terminal ? 0u : 0x102u))
            throw new InvalidOperationException("Performance retained process liveness differs.");
        NativeFileTime creation, exit, kernel, user;
        if (!GetProcessTimes(process, out creation, out exit, out kernel, out user))
            throw new Win32Exception(Marshal.GetLastWin32Error(), "Performance retained process time is unavailable.");
        long start = checked((long)(((ulong)creation.High << 32) | creation.Low));
        long end = checked((long)(((ulong)exit.High << 32) | exit.Low));
        if (start <= 0 || (expectedCreationFileTime != 0 && start != expectedCreationFileTime) ||
            (terminal && end <= start))
            throw new InvalidOperationException("Performance native process lifetime differs.");
        if (WaitForSingleObject(process, 0) != state || GetProcessId(process) != expectedPid)
            throw new InvalidOperationException("Performance process lifetime changed during capture.");
        return new long[] { start, end };
    }

    private static FirstClearIdentity ReadFirstClearIdentity(IntPtr process, uint expectedPid,
        IntPtr main, IntPtr list) {
        uint mainPid, listPid;
        uint mainThread = GetWindowThreadProcessId(main, out mainPid);
        uint listThread = GetWindowThreadProcessId(list, out listPid);
        StringBuilder mainClass = new StringBuilder(128), listClass = new StringBuilder(128);
        if (process == IntPtr.Zero || GetProcessId(process) != expectedPid ||
            WaitForSingleObject(process, 0) != 0x102 ||
            main == IntPtr.Zero || list == IntPtr.Zero || mainThread == 0 || listThread == 0 ||
            mainPid != expectedPid || listPid != expectedPid || mainThread != listThread ||
            GetClassName(main, mainClass, mainClass.Capacity) == 0 ||
            GetClassName(list, listClass, listClass.Capacity) == 0 ||
            mainClass.ToString() != "DarkReNamerWindow" ||
            listClass.ToString() != "SysListView32" || GetAncestor(list, 2) != main ||
            GetParent(list) != main || GetDlgCtrlID(list) != 1000)
            throw new InvalidOperationException("First-clear native lifetime or window identity is unavailable.");
        return new FirstClearIdentity { ProcessId = expectedPid,
            CreationFileTime = ReadCreationFileTime(process), MainHandle = main.ToInt64(),
            ListHandle = list.ToInt64(), MainThreadId = mainThread, ListThreadId = listThread,
            MainClass = mainClass.ToString(), ListClass = listClass.ToString(),
            ListParent = GetParent(list).ToInt64(), ListControlId = GetDlgCtrlID(list) };
    }

    public static FirstClearIdentity CaptureFirstClearIdentity(IntPtr process, uint expectedPid,
        IntPtr main, IntPtr list) {
        return ReadFirstClearIdentity(process, expectedPid, main, list);
    }

    public static FirstClearPoll ReadBoundListViewItemCount(IntPtr process, FirstClearIdentity original) {
        FirstClearPoll poll = new FirstClearPoll { Status = "identity-unavailable",
            CountStatus = "not-run", ResponseStatus = "not-run" };
        FirstClearIdentity before, after;
        try {
            before = ReadFirstClearIdentity(process, original.ProcessId,
                new IntPtr(original.MainHandle), new IntPtr(original.ListHandle));
            if (!SameFirstClearIdentity(original, before)) return poll;
            poll.CreationFileTime = before.CreationFileTime;
        } catch (Exception) { return poll; }
        IntPtr result;
        SetLastErrorNative(0);
        long countStart = System.Diagnostics.Stopwatch.GetTimestamp();
        IntPtr countReturn = SendMessageTimeoutW(new IntPtr(original.ListHandle), 0x1004,
            IntPtr.Zero, IntPtr.Zero, 3, 50, out result);
        poll.CountError = Marshal.GetLastWin32Error();
        poll.CountElapsedMs = (System.Diagnostics.Stopwatch.GetTimestamp() - countStart) *
            1000.0 / System.Diagnostics.Stopwatch.Frequency;
        if (countReturn == IntPtr.Zero) {
            poll.CountStatus = poll.CountError == 1460 ? "timeout" : "failed";
        } else {
            long value = result.ToInt64();
            if (value >= 0 && value <= 10000) {
                poll.CountStatus = "returned";
                poll.RowCount = checked((int)value);
            } else {
                poll.CountStatus = "invalid-result";
            }
        }
        try {
            after = ReadFirstClearIdentity(process, original.ProcessId,
                new IntPtr(original.MainHandle), new IntPtr(original.ListHandle));
            poll.Status = SameFirstClearIdentity(original, after) ? "identity-bound" : "identity-drift";
        } catch (Exception) { poll.Status = "identity-unavailable"; }
        if (poll.Status != "identity-bound") poll.RowCount = null;
        return poll;
    }

    public static FirstClearPoll PollFirstClear(IntPtr process, FirstClearIdentity original) {
        FirstClearPoll poll = new FirstClearPoll { Status = "identity-unavailable",
            CountStatus = "not-run", ResponseStatus = "not-run" };
        FirstClearIdentity before, after;
        try {
            before = ReadFirstClearIdentity(process, original.ProcessId,
                new IntPtr(original.MainHandle), new IntPtr(original.ListHandle));
            if (!SameFirstClearIdentity(original, before)) return poll;
            poll.CreationFileTime = before.CreationFileTime;
        } catch (Exception) { return poll; }
        IntPtr result;
        SetLastErrorNative(0);
        long countStart = System.Diagnostics.Stopwatch.GetTimestamp();
        IntPtr countReturn = SendMessageTimeoutW(new IntPtr(original.ListHandle), 0x1004,
            IntPtr.Zero, IntPtr.Zero, 3, 50, out result);
        poll.CountError = Marshal.GetLastWin32Error();
        poll.CountElapsedMs = (System.Diagnostics.Stopwatch.GetTimestamp() - countStart) *
            1000.0 / System.Diagnostics.Stopwatch.Frequency;
        poll.CountStatus = countReturn == IntPtr.Zero ? "failed" : "returned";
        if (countReturn != IntPtr.Zero && result.ToInt64() >= 0 && result.ToInt64() <= 10000)
            poll.RowCount = checked((int)result.ToInt64());
        else if (countReturn != IntPtr.Zero) poll.CountStatus = "invalid-result";
        SetLastErrorNative(0);
        long responseStart = System.Diagnostics.Stopwatch.GetTimestamp();
        IntPtr responseReturn = SendMessageTimeoutW(new IntPtr(original.MainHandle), 0,
            IntPtr.Zero, IntPtr.Zero, 3, 50, out result);
        poll.ResponseError = Marshal.GetLastWin32Error();
        poll.ResponseElapsedMs = (System.Diagnostics.Stopwatch.GetTimestamp() - responseStart) *
            1000.0 / System.Diagnostics.Stopwatch.Frequency;
        poll.ResponseStatus = responseReturn == IntPtr.Zero ? "failed" : "returned";
        try {
            after = ReadFirstClearIdentity(process, original.ProcessId,
                new IntPtr(original.MainHandle), new IntPtr(original.ListHandle));
            poll.Status = SameFirstClearIdentity(original, after) ? "identity-bound" : "identity-drift";
        } catch (Exception) { poll.Status = "identity-unavailable"; }
        if (poll.Status != "identity-bound") poll.RowCount = null;
        return poll;
    }

    private static bool SameFirstClearIdentity(FirstClearIdentity a, FirstClearIdentity b) {
        return a.ProcessId == b.ProcessId && a.CreationFileTime == b.CreationFileTime &&
            a.MainHandle == b.MainHandle && a.ListHandle == b.ListHandle &&
            a.MainThreadId == b.MainThreadId && a.ListThreadId == b.ListThreadId &&
            a.MainClass == b.MainClass && a.ListClass == b.ListClass &&
            a.ListParent == b.ListParent && a.ListControlId == b.ListControlId;
    }

    [ThreadStatic] private static PerformanceCommandDiagnostic lastPerformanceCommandDiagnostic;
    public static PerformanceCommandDiagnostic LastPerformanceCommandDiagnostic {
        get { return lastPerformanceCommandDiagnostic; }
    }

    public static string ClassifyPerformanceCommandSend(bool sent, int errorCode) {
        return sent ? "success" : errorCode == 1460 ? "timeout" :
            errorCode != 0 ? "native_error" : "failure_unknown";
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct Point { public int X; public int Y; }

    [StructLayout(LayoutKind.Sequential)]
    public struct Rect { public int Left; public int Top; public int Right; public int Bottom; }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeMonitorInfo {
        public uint Size;
        public Rect Monitor;
        public Rect Work;
        public uint Flags;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeScrollInfo {
        public uint Size;
        public uint Mask;
        public int Minimum;
        public int Maximum;
        public uint Page;
        public int Position;
        public int TrackPosition;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeScrollBarInfo {
        public uint Size;
        public Rect Bounds;
        public int LineButtonSize;
        public int ThumbTop;
        public int ThumbBottom;
        public int Reserved;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 6)] public uint[] States;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct MENUITEMINFO {
        public uint Size;
        public uint Mask;
        public uint Type;
        public uint State;
        public uint Id;
        public IntPtr SubMenu;
        public IntPtr CheckedBitmap;
        public IntPtr UncheckedBitmap;
        public UIntPtr ItemData;
        public IntPtr TypeData;
        public uint TextLength;
        public IntPtr ItemBitmap;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct KEYBDINPUT {
        public ushort virtualKey;
        public ushort scanCode;
        public uint flags;
        public uint time;
        public UIntPtr extraInfo;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MOUSEINPUT {
        public int x;
        public int y;
        public uint mouseData;
        public uint flags;
        public uint time;
        public UIntPtr extraInfo;
    }

    [StructLayout(LayoutKind.Explicit)]
    private struct INPUTUNION {
        [FieldOffset(0)] public KEYBDINPUT keyboard;
        [FieldOffset(0)] public MOUSEINPUT mouse;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct INPUT {
        public uint type;
        public INPUTUNION value;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct HIGHCONTRAST {
        public uint size;
        public uint flags;
        public IntPtr scheme;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct RTL_OSVERSIONINFOEX {
        public uint size;
        public uint major;
        public uint minor;
        public uint build;
        public uint platform;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string servicePack;
        public ushort servicePackMajor;
        public ushort servicePackMinor;
        public ushort suiteMask;
        public byte productType;
        public byte reserved;
    }

    [DllImport("user32.dll", SetLastError = true)]
    private static extern uint SendInput(uint count, INPUT[] inputs, int size);
    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool GetCursorPos(out Point point);
    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")]
    public static extern IntPtr WindowFromPoint(Point point);
    [DllImport("user32.dll")]
    public static extern IntPtr GetAncestor(IntPtr window, uint flags);
    [DllImport("user32.dll", SetLastError = true)]
    private static extern int GetSystemMetrics(int index);
    [DllImport("user32.dll", EntryPoint = "SystemParametersInfoW", SetLastError = true)]
    private static extern bool ReadSystemWorkArea(uint action, uint parameter, out Rect value, uint flags);
    [DllImport("user32.dll")]
    private static extern IntPtr MonitorFromWindow(IntPtr window, uint flags);
    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool GetMonitorInfoW(IntPtr monitor, ref NativeMonitorInfo info);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern int GetWindowTextW(IntPtr window, StringBuilder value, int capacity);
    [DllImport("user32.dll")]
    private static extern IntPtr GetWindow(IntPtr window, uint command);
    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool GetScrollInfo(IntPtr window, int bar, ref NativeScrollInfo info);
    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool GetScrollBarInfo(IntPtr window, int objectId, ref NativeScrollBarInfo info);
    [DllImport("user32.dll")]
    public static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll")]
    public static extern bool IsWindowEnabled(IntPtr window);
    [DllImport("user32.dll")]
    private static extern IntPtr GetMenu(IntPtr window);
    [DllImport("user32.dll")]
    private static extern uint GetMenuState(IntPtr menu, uint item, uint flags);
    [DllImport("user32.dll")]
    private static extern int GetMenuItemCount(IntPtr menu);
    [DllImport("user32.dll")]
    private static extern IntPtr GetSubMenu(IntPtr menu, int position);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool GetMenuItemInfoW(
        IntPtr menu, uint item, bool byPosition, ref MENUITEMINFO info);
    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool GetMenuItemRect(
        IntPtr window, IntPtr menu, uint item, out Rect rect);
    [DllImport("user32.dll")]
    private static extern IntPtr SendMessageW(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll", SetLastError = true)]
    public static extern bool SetWindowPos(
        IntPtr window, IntPtr insertAfter, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")]
    private static extern bool EnumWindows(EnumWindowsCallback callback, IntPtr parameter);
    [DllImport("user32.dll")]
    private static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetClassName(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool SystemParametersInfo(uint action, uint parameter, ref HIGHCONTRAST value, uint flags);
    [DllImport("user32.dll")]
    private static extern uint GetSysColor(int index);
    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool SetSysColors(int count, int[] indices, uint[] colors);
    [DllImport("uxtheme.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern int GetCurrentThemeName(
        StringBuilder themeFileName,
        int maximumNameCharacters,
        StringBuilder colorName,
        int maximumColorCharacters,
        StringBuilder sizeName,
        int maximumSizeCharacters);
    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool OpenClipboard(IntPtr owner);
    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool CloseClipboard();
    [DllImport("user32.dll", SetLastError = true)]
    private static extern uint EnumClipboardFormats(uint format);
    [DllImport("user32.dll", SetLastError = true)]
    private static extern IntPtr GetClipboardData(uint format);
    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool EmptyClipboard();
    [DllImport("user32.dll")]
    public static extern uint GetClipboardSequenceNumber();
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr GlobalLock(IntPtr memory);
    [DllImport("kernel32.dll")]
    private static extern bool GlobalUnlock(IntPtr memory);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern UIntPtr GlobalSize(IntPtr memory);
    [DllImport("kernel32.dll", EntryPoint = "SetLastError")]
    private static extern void SetLastErrorNative(uint code);
    [DllImport("ntdll.dll", CharSet = CharSet.Unicode)]
    private static extern int RtlGetVersion(ref RTL_OSVERSIONINFOEX version);

    private static uint[] EnumerateClipboardFormats() {
        List<uint> formats = new List<uint>();
        uint previous = 0;
        while (true) {
            SetLastErrorNative(0);
            uint current = EnumClipboardFormats(previous);
            if (current == 0) {
                int error = Marshal.GetLastWin32Error();
                if (error != 0) { throw new Win32Exception(error); }
                return formats.ToArray();
            }
            formats.Add(current);
            previous = current;
            if (formats.Count > 64) {
                throw new InvalidOperationException("Clipboard format count exceeded the acceptance bound.");
            }
        }
    }

    private static string ReadClipboardUnicodeText(uint[] formats) {
        if (Array.IndexOf(formats, 13U) < 0) { return null; }
        IntPtr memory = GetClipboardData(13);
        if (memory == IntPtr.Zero) {
            throw new Win32Exception(Marshal.GetLastWin32Error());
        }
        ulong byteCount = GlobalSize(memory).ToUInt64();
        if (byteCount < 2 || byteCount > 2 * 1024 * 1024 || (byteCount & 1) != 0) {
            throw new InvalidOperationException("Clipboard Unicode text allocation is invalid or over limit.");
        }
        IntPtr pointer = GlobalLock(memory);
        if (pointer == IntPtr.Zero) {
            throw new Win32Exception(Marshal.GetLastWin32Error());
        }
        try {
            string allocation = Marshal.PtrToStringUni(pointer, checked((int)(byteCount / 2)));
            int terminator = allocation.IndexOf('\0');
            if (terminator < 0) {
                throw new InvalidOperationException("Clipboard Unicode text is not terminated.");
            }
            return allocation.Substring(0, terminator);
        }
        finally {
            GlobalUnlock(memory);
        }
    }

    private static ClipboardSnapshot ReadOpenClipboardSnapshot() {
        uint sequence = GetClipboardSequenceNumber();
        uint[] formats = EnumerateClipboardFormats();
        string text = ReadClipboardUnicodeText(formats);
        if (GetClipboardSequenceNumber() != sequence) {
            throw new InvalidOperationException("Clipboard changed during one acceptance observation.");
        }
        return new ClipboardSnapshot {
            SequenceNumber = sequence,
            Formats = formats,
            UnicodeText = text
        };
    }

    public static ClipboardSnapshot ReadClipboardSnapshot() {
        if (!OpenClipboard(IntPtr.Zero)) {
            throw new Win32Exception(Marshal.GetLastWin32Error());
        }
        try { return ReadOpenClipboardSnapshot(); }
        finally {
            if (!CloseClipboard()) { throw new Win32Exception(Marshal.GetLastWin32Error()); }
        }
    }

    private static bool RequiresEmptyClipboardInitialization(ClipboardSnapshot snapshot) {
        if (snapshot == null || snapshot.Formats == null) {
            throw new InvalidOperationException("Clipboard preflight snapshot is incomplete.");
        }
        if (snapshot.Formats.Length != 0 || snapshot.UnicodeText != null) {
            throw new InvalidOperationException(
                "Clipboard acceptance requires an initially empty Clipboard and will not clear existing data.");
        }
        return snapshot.SequenceNumber == 0;
    }

    public static ClipboardSnapshot ReadOrInitializeEmptyClipboardSnapshot() {
        if (!OpenClipboard(IntPtr.Zero)) {
            throw new Win32Exception(Marshal.GetLastWin32Error());
        }
        try {
            ClipboardSnapshot snapshot = ReadOpenClipboardSnapshot();
            if (!RequiresEmptyClipboardInitialization(snapshot)) { return snapshot; }
            if (!EmptyClipboard()) {
                throw new Win32Exception(Marshal.GetLastWin32Error());
            }
            ClipboardSnapshot initialized = ReadOpenClipboardSnapshot();
            if (initialized.SequenceNumber == 0 || initialized.Formats.Length != 0 ||
                initialized.UnicodeText != null) {
                throw new InvalidOperationException(
                    "Empty Clipboard initialization did not establish a nonzero empty baseline.");
            }
            return initialized;
        }
        finally {
            if (!CloseClipboard()) { throw new Win32Exception(Marshal.GetLastWin32Error()); }
        }
    }

    public static string ClearClipboardIfOwned(uint expectedSequence, string expectedText) {
        if (!OpenClipboard(IntPtr.Zero)) {
            throw new Win32Exception(Marshal.GetLastWin32Error());
        }
        try {
            ClipboardSnapshot snapshot = ReadOpenClipboardSnapshot();
            if (snapshot.SequenceNumber != expectedSequence) { return "sequence_changed"; }
            if (!String.Equals(snapshot.UnicodeText, expectedText, StringComparison.Ordinal)) {
                return "text_changed";
            }
            bool unicode = false;
            foreach (uint format in snapshot.Formats) {
                if (format == 13) { unicode = true; }
                else if (format != 1 && format != 7 && format != 16) {
                    return "foreign_format";
                }
            }
            if (!unicode || snapshot.Formats.Length == 0) { return "text_format_missing"; }
            if (!EmptyClipboard()) {
                throw new Win32Exception(Marshal.GetLastWin32Error());
            }
            if (EnumerateClipboardFormats().Length != 0) {
                throw new InvalidOperationException("Clipboard was not empty after guarded cleanup.");
            }
            return "cleared";
        }
        finally {
            if (!CloseClipboard()) { throw new Win32Exception(Marshal.GetLastWin32Error()); }
        }
    }

    private static void Send(ushort virtualKey, ushort scanCode, uint flags) {
        INPUT input = new INPUT {
            type = 1,
            value = new INPUTUNION {
                keyboard = new KEYBDINPUT {
                    virtualKey = virtualKey,
                    scanCode = scanCode,
                    flags = flags,
                    time = 0,
                    extraInfo = UIntPtr.Zero
                }
            }
        };
        if (SendInput(1, new [] { input }, Marshal.SizeOf(typeof(INPUT))) != 1) {
            throw new Win32Exception(Marshal.GetLastWin32Error());
        }
    }

    public static void KeyDown(ushort virtualKey) { Send(virtualKey, 0, 0); }
    public static void KeyUp(ushort virtualKey) { Send(virtualKey, 0, 2); }
    public static void Tap(ushort virtualKey) { KeyDown(virtualKey); KeyUp(virtualKey); }
    public static void TapExtended(ushort virtualKey) {
        Send(virtualKey, 0, 1);
        Send(virtualKey, 0, 3);
    }

    public static void TypeUnicode(string value) {
        foreach (char unit in value) {
            Send(0, unit, 4);
            Send(0, unit, 4 | 2);
        }
    }

    public static void ReleaseModifiers() {
        List<Exception> errors = new List<Exception>();
        foreach (ushort key in new ushort[] { 0x10, 0x11, 0x12 }) {
            try { KeyUp(key); }
            catch (Exception error) { errors.Add(error); }
        }
        if (errors.Count != 0) throw new AggregateException("Modifier release failed.", errors);
    }

    private static bool TryGetMenuCommandState(IntPtr menu, uint command, out uint state) {
        state = GetMenuState(menu, command, 0);
        if (state != UInt32.MaxValue) { return true; }
        int count = GetMenuItemCount(menu);
        if (count < 0) {
            throw new InvalidOperationException("The native menu could not be inspected.");
        }
        for (int position = 0; position < count; position++) {
            IntPtr submenu = GetSubMenu(menu, position);
            if (submenu != IntPtr.Zero && TryGetMenuCommandState(submenu, command, out state)) {
                return true;
            }
        }
        return false;
    }

    private static MENUITEMINFO ReadMenuItem(IntPtr menu, int position) {
        MENUITEMINFO info = new MENUITEMINFO {
            Size = (uint)Marshal.SizeOf(typeof(MENUITEMINFO)),
            Mask = 0x00000107
        };
        if (!GetMenuItemInfoW(menu, (uint)position, true, ref info)) {
            throw new Win32Exception(Marshal.GetLastWin32Error());
        }
        return info;
    }

    private static void ReadNativeMenuTree(
        IntPtr menu,
        List<int> path,
        List<NativeMenuItemMeasurement> rows,
        int depth) {
        if (depth > 3) {
            throw new InvalidOperationException("Native menu depth exceeded its bound.");
        }
        int count = GetMenuItemCount(menu);
        if (count < 0 || count > 32) {
            throw new InvalidOperationException("Native menu item count is invalid or over limit.");
        }
        for (int position = 0; position < count; position++) {
            uint state = GetMenuState(menu, (uint)position, 0x400);
            if (state == UInt32.MaxValue) {
                throw new Win32Exception(Marshal.GetLastWin32Error());
            }
            MENUITEMINFO info = ReadMenuItem(menu, position);
            bool separator = (info.Type & 0x800) != 0;
            bool submenu = info.SubMenu != IntPtr.Zero;
            rows.Add(new NativeMenuItemMeasurement {
                MenuPath = path.ToArray(),
                Position = position,
                ItemType = separator ? "separator" : submenu ? "submenu" : "command",
                CommandId = separator || submenu ? (int?)null : checked((int)info.Id),
                StateFlags = state & 0xFF,
                Enabled = (state & 0x3) == 0,
                Checked = (state & 0x8) != 0
            });
            if (rows.Count > 128) {
                throw new InvalidOperationException("Native menu tree exceeded its item bound.");
            }
            if (submenu) {
                path.Add(position);
                ReadNativeMenuTree(info.SubMenu, path, rows, depth + 1);
                path.RemoveAt(path.Count - 1);
            }
        }
    }

    private static InvalidOperationException NoNativeMenuException(IntPtr window) {
        uint processId;
        GetWindowThreadProcessId(window, out processId);
        StringBuilder className = new StringBuilder(128);
        GetClassName(window, className, className.Capacity);
        return new InvalidOperationException(
            "The application window has no native menu (hwnd=" +
            window.ToInt64().ToString(System.Globalization.CultureInfo.InvariantCulture) +
            ", pid=" + processId.ToString(System.Globalization.CultureInfo.InvariantCulture) +
            ", class=" + className.ToString() + ").");
    }

    public static NativeMenuItemMeasurement[] ReadNativeMenuTree(IntPtr window) {
        IntPtr root = GetMenu(window);
        if (root == IntPtr.Zero) {
            throw NoNativeMenuException(window);
        }
        List<NativeMenuItemMeasurement> rows = new List<NativeMenuItemMeasurement>();
        ReadNativeMenuTree(root, new List<int>(), rows, 0);
        return rows.ToArray();
    }

    private static void ReadHighlightedNativeMenuItems(
        IntPtr window,
        IntPtr menu,
        List<int> path,
        List<NativeMenuHighlightMeasurement> rows,
        int depth) {
        if (depth > 3) {
            throw new InvalidOperationException("Native highlighted menu depth exceeded its bound.");
        }
        int count = GetMenuItemCount(menu);
        if (count < 0 || count > 32) {
            throw new InvalidOperationException("Native highlighted menu item count is invalid or over limit.");
        }
        for (int position = 0; position < count; position++) {
            uint state = GetMenuState(menu, (uint)position, 0x400);
            if (state == UInt32.MaxValue) {
                throw new Win32Exception(Marshal.GetLastWin32Error());
            }
            MENUITEMINFO info = ReadMenuItem(menu, position);
            bool separator = (info.Type & 0x800) != 0;
            bool submenu = info.SubMenu != IntPtr.Zero;
            if ((state & 0x80) != 0) {
                Rect rect;
                IntPtr itemOwner = depth == 0 ? window : IntPtr.Zero;
                if (!GetMenuItemRect(itemOwner, menu, (uint)position, out rect)) {
                    throw new Win32Exception(Marshal.GetLastWin32Error());
                }
                rows.Add(new NativeMenuHighlightMeasurement {
                    MenuPath = path.ToArray(),
                    Position = position,
                    CommandId = separator || submenu ? (int?)null : checked((int)info.Id),
                    StateFlags = state & 0xFF,
                    Left = rect.Left,
                    Top = rect.Top,
                    Right = rect.Right,
                    Bottom = rect.Bottom
                });
                if (rows.Count > 4) {
                    throw new InvalidOperationException("Native highlighted menu count exceeded its bound.");
                }
            }
            if (submenu) {
                path.Add(position);
                ReadHighlightedNativeMenuItems(window, info.SubMenu, path, rows, depth + 1);
                path.RemoveAt(path.Count - 1);
            }
        }
    }

    public static NativeMenuHighlightMeasurement[] ReadHighlightedNativeMenuItems(IntPtr window) {
        IntPtr root = GetMenu(window);
        if (root == IntPtr.Zero) {
            throw NoNativeMenuException(window);
        }
        List<NativeMenuHighlightMeasurement> rows = new List<NativeMenuHighlightMeasurement>();
        ReadHighlightedNativeMenuItems(window, root, new List<int>(), rows, 0);
        return rows.ToArray();
    }

    public static bool IsMenuCommandEnabled(IntPtr window, uint command) {
        IntPtr root = GetMenu(window);
        if (root == IntPtr.Zero) {
            throw NoNativeMenuException(window);
        }
        uint state;
        if (!TryGetMenuCommandState(root, command, out state)) {
            throw new InvalidOperationException("The native menu command was not found.");
        }
        return (state & 3) == 0;
    }

    public static bool IsMenuCommandChecked(IntPtr window, uint command) {
        IntPtr root = GetMenu(window);
        if (root == IntPtr.Zero) {
            throw NoNativeMenuException(window);
        }
        uint state;
        if (!TryGetMenuCommandState(root, command, out state)) {
            throw new InvalidOperationException("The native menu command was not found.");
        }
        return (state & 8) != 0;
    }

    public static void SendMenuCommand(IntPtr window, uint command) {
        SendMessageW(window, 0x0111, new IntPtr(command), IntPtr.Zero);
    }

    public static void SendBoundPerformanceCommand(IntPtr window, uint expectedProcessId, uint command) {
        SendBoundPerformanceCommand(window, expectedProcessId, command, "unspecified");
    }

    public static void SendBoundPerformanceCommand(
        IntPtr window, uint expectedProcessId, uint command, string scenarioPhase) {
        lastPerformanceCommandDiagnostic = null;
        if (String.IsNullOrEmpty(scenarioPhase) || scenarioPhase.Length > 64)
            throw new ArgumentException("Invalid performance command phase.");
        PerformanceCommandDiagnostic diagnostic = new PerformanceCommandDiagnostic {
            CommandId = command, ScenarioPhase = scenarioPhase, Status = "pre_send_rejected"
        };
        lastPerformanceCommandDiagnostic = diagnostic;
        uint processId;
        if (GetWindowThreadProcessId(window, out processId) == 0 || processId != expectedProcessId ||
            !IsMenuCommandEnabled(window, command))
            throw new InvalidOperationException("Performance command target or menu state is invalid.");
        IntPtr result;
        long begun = System.Diagnostics.Stopwatch.GetTimestamp();
        SetLastErrorNative(0);
        IntPtr nativeReturn = SendMessageTimeoutW(window, 0x0111, new IntPtr(command), IntPtr.Zero, 3, 5000, out result);
        int errorCode = Marshal.GetLastWin32Error();
        long ended = System.Diagnostics.Stopwatch.GetTimestamp();
        bool sent = nativeReturn != IntPtr.Zero;
        diagnostic.NativeReturn = nativeReturn.ToInt64();
        diagnostic.MessageResult = sent ? result.ToInt64() : (long?)null;
        diagnostic.ErrorCode = errorCode;
        diagnostic.ElapsedMs = (ended - begun) * 1000.0 / System.Diagnostics.Stopwatch.Frequency;
        diagnostic.Status = ClassifyPerformanceCommandSend(sent, errorCode);
        if (!sent)
            throw new InvalidOperationException("Performance menu command send failed: " +
                diagnostic.Status + " (error " + errorCode + ", command " + command +
                ", phase " + scenarioPhase + ").");
    }

    private static void EnumerateWindowsChecked(EnumWindowsCallback callback) {
        Exception callbackError = null;
        bool complete = EnumWindows(delegate(IntPtr window, IntPtr parameter) {
            try { return callback(window, parameter); }
            catch (Exception error) { callbackError = error; return false; }
        }, IntPtr.Zero);
        if (callbackError != null)
            throw new InvalidOperationException("Native window enumeration failed.", callbackError);
        if (!complete)
            throw new InvalidOperationException("Native window enumeration did not complete.");
    }

    public static IntPtr FindVisiblePopupMenu(uint expectedProcessId) {
        IntPtr match = IntPtr.Zero;
        int matches = 0;
        EnumerateWindowsChecked(delegate(IntPtr window, IntPtr parameter) {
            if (!IsWindowVisible(window)) { return true; }
            uint processId;
            GetWindowThreadProcessId(window, out processId);
            if (processId != expectedProcessId) { return true; }
            StringBuilder className = new StringBuilder(32);
            if (GetClassName(window, className, className.Capacity) > 0 &&
                String.Equals(className.ToString(), "#32768", StringComparison.Ordinal)) {
                match = window;
                matches++;
            }
            return true;
        });
        if (matches > 1) {
            throw new InvalidOperationException("More than one visible native menu popup was found.");
        }
        return match;
    }

    public static NativePopupMeasurement[] ReadVisibleNativeMenuPopups(uint expectedProcessId) {
        List<NativePopupMeasurement> rows = new List<NativePopupMeasurement>();
        EnumerateWindowsChecked(delegate(IntPtr window, IntPtr parameter) {
            if (!IsWindowVisible(window)) { return true; }
            uint processId;
            GetWindowThreadProcessId(window, out processId);
            if (processId != expectedProcessId) { return true; }
            StringBuilder className = new StringBuilder(32);
            if (GetClassName(window, className, className.Capacity) > 0 &&
                String.Equals(className.ToString(), "#32768", StringComparison.Ordinal)) {
                Rect rect;
                if (!GetWindowRect(window, out rect)) {
                    throw new Win32Exception(Marshal.GetLastWin32Error());
                }
                rows.Add(new NativePopupMeasurement {
                    Handle = window.ToInt64(), ProcessId = processId,
                    ClassName = className.ToString(),
                    Left = rect.Left, Top = rect.Top, Right = rect.Right, Bottom = rect.Bottom
                });
                if (rows.Count > 2) {
                    throw new InvalidOperationException("Visible native menu popup count exceeded its bound.");
                }
            }
            return true;
        });
        rows.Sort(delegate(NativePopupMeasurement left, NativePopupMeasurement right) {
            return left.Handle.CompareTo(right.Handle);
        });
        return rows.ToArray();
    }

    public static HighContrastSnapshot GetHighContrastSnapshot() {
        int slot = System.Threading.Interlocked.Increment(ref highContrastReads) - 1;
        if (slot >= MaxHighContrastReads) {
            System.Threading.Interlocked.Decrement(ref highContrastReads);
            throw new InvalidOperationException("High Contrast snapshot read limit exceeded.");
        }
        HIGHCONTRAST value = new HIGHCONTRAST();
        value.size = (uint)Marshal.SizeOf(typeof(HIGHCONTRAST));
        if (!SystemParametersInfo(0x42, value.size, ref value, 0)) {
            throw new Win32Exception(Marshal.GetLastWin32Error());
        }
        // Treat the GET pointer as borrowed in this bounded observer. Copy it
        // synchronously without freeing it; the OS reclaims any allocation at
        // process exit. Retain at most 128 pointer values for that lifetime.
        retainedSchemePointers[slot] = value.scheme;
        const int themePathCapacity = 512;
        const int themeComponentCapacity = 128;
        StringBuilder themePath = new StringBuilder(themePathCapacity);
        StringBuilder themeColor = new StringBuilder(themeComponentCapacity);
        StringBuilder themeSize = new StringBuilder(themeComponentCapacity);
        int themeResult = GetCurrentThemeName(
            themePath,
            themePathCapacity,
            themeColor,
            themeComponentCapacity,
            themeSize,
            themeComponentCapacity);
        if (themeResult != 0) { Marshal.ThrowExceptionForHR(themeResult); }
        if (themePath.Length == 0 || themePath.Length >= themePathCapacity - 1 ||
            themeColor.Length == 0 || themeColor.Length >= themeComponentCapacity - 1 ||
            themeSize.Length == 0 || themeSize.Length >= themeComponentCapacity - 1 ||
            !System.IO.Path.IsPathRooted(themePath.ToString())) {
            throw new InvalidOperationException("The active visual-style identity is unavailable or truncated.");
        }
        return new HighContrastSnapshot {
            Flags = value.flags,
            Scheme = value.scheme == IntPtr.Zero ? null : Marshal.PtrToStringUni(value.scheme),
            Window = GetSysColor(5),
            WindowText = GetSysColor(8),
            ButtonFace = GetSysColor(15),
            ButtonText = GetSysColor(18),
            Highlight = GetSysColor(13),
            HighlightText = GetSysColor(14),
            GrayText = GetSysColor(17),
            HotLight = GetSysColor(26),
            ThemePath = themePath.ToString(),
            ThemeColor = themeColor.ToString(),
            ThemeSize = themeSize.ToString()
        };
    }

    public static bool HighContrastEnabled() {
        return (GetHighContrastSnapshot().Flags & 1) != 0;
    }

    public static void ApplyHighContrast(uint flags, string scheme) {
        IntPtr schemeBuffer = IntPtr.Zero;
        try {
            if (scheme != null) { schemeBuffer = Marshal.StringToHGlobalUni(scheme); }
            HIGHCONTRAST value = new HIGHCONTRAST {
                size = (uint)Marshal.SizeOf(typeof(HIGHCONTRAST)),
                flags = flags,
                scheme = schemeBuffer
            };
            if (!SystemParametersInfo(0x43, value.size, ref value, 0x2)) {
                throw new Win32Exception(Marshal.GetLastWin32Error());
            }
        }
        finally {
            if (schemeBuffer != IntPtr.Zero) { Marshal.FreeHGlobal(schemeBuffer); }
        }
    }

    public static void SetHighContrastColors(
        uint window,
        uint windowText,
        uint buttonFace,
        uint buttonText,
        uint highlight,
        uint highlightText,
        uint grayText,
        uint hotLight) {
        int[] indices = new int[] { 5, 8, 15, 18, 13, 14, 17, 26 };
        uint[] colors = new uint[] {
            window, windowText, buttonFace, buttonText,
            highlight, highlightText, grayText, hotLight
        };
        if (!SetSysColors(indices.Length, indices, colors)) {
            throw new Win32Exception(Marshal.GetLastWin32Error());
        }
    }

    private static bool observerClipboardHeld;

    public static Point ReadCursor() {
        Point point;
        if (!GetCursorPos(out point)) throw new Win32Exception(Marshal.GetLastWin32Error());
        return point;
    }
    public static long[] ReadBoundCursor(IntPtr main, uint expectedProcessId) {
        Point point = ReadCursor();
        IntPtr hit = WindowFromPoint(point);
        uint processId;
        IntPtr root = GetAncestor(hit, 2);
        if (hit == IntPtr.Zero || root != main || GetWindowThreadProcessId(hit, out processId) == 0
            || processId != expectedProcessId)
            throw new InvalidOperationException("Appearance cursor is outside the bound main window.");
        return new [] { (long)point.X, point.Y, hit.ToInt64(), root.ToInt64() };
    }

    public static void MoveCursor(int x, int y) {
        if (!SetCursorPos(x, y)) throw new Win32Exception(Marshal.GetLastWin32Error());
        Point actual = ReadCursor();
        if (actual.X != x || actual.Y != y) {
            throw new InvalidOperationException("Windows did not retain the exact observer cursor position.");
        }
    }

    private static void SendMouseButton(uint flags) {
        INPUT input = new INPUT {
            type = 0,
            value = new INPUTUNION {
                mouse = new MOUSEINPUT { flags = flags, extraInfo = UIntPtr.Zero }
            }
        };
        if (SendInput(1, new [] { input }, Marshal.SizeOf(typeof(INPUT))) != 1) {
            throw new Win32Exception(Marshal.GetLastWin32Error());
        }
    }

    public static void Click() { SendMouseButton(0x0002); SendMouseButton(0x0004); }
    public static void PressLeftButton() { SendMouseButton(0x0002); }
    public static void ReleaseLeftButton() { SendMouseButton(0x0004); }
    [DllImport("user32.dll", SetLastError = true)]
    private static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, IntPtr wParam,
        IntPtr lParam, uint flags, uint timeout, out IntPtr result);
    public static void PopOwnedTooltip(IntPtr tooltip, uint expectedProcessId) {
        uint processId;
        StringBuilder name = new StringBuilder(64);
        if (GetWindowThreadProcessId(tooltip, out processId) == 0 || processId != expectedProcessId
            || GetClassName(tooltip, name, name.Capacity) == 0
            || !String.Equals(name.ToString(), "tooltips_class32", StringComparison.OrdinalIgnoreCase))
            throw new InvalidOperationException("Tooltip dismissal target is not owned by the bound application.");
        IntPtr result;
        if (SendMessageTimeoutW(tooltip, 0x041C, IntPtr.Zero, IntPtr.Zero, 3, 500, out result) == IntPtr.Zero)
            throw new Win32Exception(Marshal.GetLastWin32Error(), "Tooltip dismissal failed or timed out.");
    }
    public static int ReadDefaultPushButtonId(IntPtr button) {
        long code = SendMessageW(button, 0x0087, IntPtr.Zero, IntPtr.Zero).ToInt64();
        if ((code & 0x2010) != 0x2010 || (code & 0x0020) != 0) return 0;
        return GetDlgCtrlID(button);
    }
    public static IntPtr FindUniqueDirectChildById(IntPtr main, int controlId, uint expectedPid) {
        IntPtr match = IntPtr.Zero;
        HashSet<IntPtr> seen = new HashSet<IntPtr>();
        IntPtr child = GetWindow(main, 5); // GW_CHILD; follow only direct HWND siblings.
        for (int inspected = 0; child != IntPtr.Zero; inspected++) {
            if (inspected >= 1024 || !seen.Add(child))
                throw new InvalidOperationException("Native main-window child enumeration cycled or exceeded its bound.");
            if (GetDlgCtrlID(child) == controlId) {
                uint childPid;
                if (GetParent(child) != main ||
                    GetWindowThreadProcessId(child, out childPid) == 0 || childPid != expectedPid ||
                    match != IntPtr.Zero)
                    throw new InvalidOperationException("Multiple or unbound native direct children share the control ID.");
                match = child;
            }
            child = GetWindow(child, 2); // GW_HWNDNEXT.
        }
        return match;
    }
    public static int ReadButtonState(IntPtr button) {
        if (button == IntPtr.Zero) throw new ArgumentException("Button handle is missing.");
        return checked((int)SendMessageW(button, 0x00F2, IntPtr.Zero, IntPtr.Zero).ToInt64());
    }
    public static void ReleaseAllButtons() {
        SendMouseButton(0x0004); SendMouseButton(0x0010); SendMouseButton(0x0040);
    }

    public static void HoldObserverClipboard() {
        if (observerClipboardHeld) throw new InvalidOperationException("Observer Clipboard hold is already active.");
        if (!OpenClipboard(IntPtr.Zero)) throw new Win32Exception(Marshal.GetLastWin32Error());
        observerClipboardHeld = true;
    }

    public static void ReleaseObserverClipboard() {
        if (!observerClipboardHeld) return;
        if (!CloseClipboard()) throw new Win32Exception(Marshal.GetLastWin32Error());
        observerClipboardHeld = false;
    }

    public static Rect ReadWorkArea() {
        Rect value;
        if (!ReadSystemWorkArea(0x0030, 0, out value, 0)) {
            throw new Win32Exception(Marshal.GetLastWin32Error());
        }
        return value;
    }

    public static Point ReadPhysicalScreenSize() {
        Point value = new Point { X = GetSystemMetrics(0), Y = GetSystemMetrics(1) };
        if (value.X <= 0 || value.Y <= 0) {
            throw new InvalidOperationException("Windows returned invalid physical screen bounds.");
        }
        return value;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
    public struct NativeLogFont {
        public int Height, Width, Escapement, Orientation, Weight;
        public byte Italic, Underline, StrikeOut, CharSet, OutPrecision, ClipPrecision, Quality, PitchAndFamily;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string FaceName;
    }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct NativeNonClientMetrics {
        public uint Size;
        public int BorderWidth, ScrollWidth, ScrollHeight, CaptionWidth, CaptionHeight;
        public NativeLogFont CaptionFont;
        public int SmallCaptionWidth, SmallCaptionHeight;
        public NativeLogFont SmallCaptionFont;
        public int MenuWidth, MenuHeight;
        public NativeLogFont MenuFont, StatusFont, MessageFont;
        public int PaddedBorderWidth;
    }
    public class WindowRenderingEnvironment {
        public long Context;
        public int Awareness;
        public bool PerMonitorV2;
        public Rect Client;
        public uint Dpi;
        public NativeLogFont MessageFont, StatusFont;
    }
    [DllImport("user32.dll")] private static extern IntPtr GetWindowDpiAwarenessContext(IntPtr window);
    [DllImport("user32.dll")] private static extern int GetAwarenessFromDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool AreDpiAwarenessContextsEqual(IntPtr first, IntPtr second);
    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetClientRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool ClientToScreen(IntPtr window, ref Point point);
    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SystemParametersInfoForDpi(uint action, uint parameter,
        ref NativeNonClientMetrics value, uint flags, uint dpi);
    public static WindowRenderingEnvironment ReadWindowRenderingEnvironment(IntPtr window, uint expectedProcessId) {
        uint processId;
        if (GetWindowThreadProcessId(window, out processId) == 0 || processId != expectedProcessId)
            throw new InvalidOperationException("Rendering environment target is outside the bound process.");
        IntPtr context = GetWindowDpiAwarenessContext(window);
        if (context == IntPtr.Zero) throw new InvalidOperationException("Target DPI awareness context is missing.");
        Rect client;
        Point origin = new Point();
        if (!GetClientRect(window, out client) || !ClientToScreen(window, ref origin))
            throw new Win32Exception(Marshal.GetLastWin32Error());
        if (client.Left != 0 || client.Top != 0 || client.Right <= 0 || client.Bottom <= 0)
            throw new InvalidOperationException("Target client geometry is invalid.");
        uint dpi = GetDpiForWindow(window);
        if (dpi == 0) throw new InvalidOperationException("Target DPI is missing.");
        NativeNonClientMetrics metrics = new NativeNonClientMetrics {
            Size = (uint)Marshal.SizeOf(typeof(NativeNonClientMetrics))
        };
        if (!SystemParametersInfoForDpi(0x29, metrics.Size, ref metrics, 0, dpi))
            throw new Win32Exception(Marshal.GetLastWin32Error());
        return new WindowRenderingEnvironment {
            Context = context.ToInt64(), Awareness = GetAwarenessFromDpiAwarenessContext(context),
            PerMonitorV2 = AreDpiAwarenessContextsEqual(context, new IntPtr(-4)), Dpi = dpi,
            Client = new Rect { Left = origin.X, Top = origin.Y,
                Right = checked(origin.X + client.Right), Bottom = checked(origin.Y + client.Bottom) },
            MessageFont = metrics.MessageFont, StatusFont = metrics.StatusFont
        };
    }
    public static int[] ReadMonitorInfo(IntPtr window) {
        IntPtr monitor = MonitorFromWindow(window, 2);
        if (monitor == IntPtr.Zero) throw new InvalidOperationException("MonitorFromWindow returned no target monitor.");
        NativeMonitorInfo info = new NativeMonitorInfo();
        info.Size = (uint)Marshal.SizeOf(typeof(NativeMonitorInfo));
        if (!GetMonitorInfoW(monitor, ref info)) throw new Win32Exception(Marshal.GetLastWin32Error());
        return new [] {
            info.Monitor.Left, info.Monitor.Top, info.Monitor.Right, info.Monitor.Bottom,
            info.Work.Left, info.Work.Top, info.Work.Right, info.Work.Bottom
        };
    }

    public static string[] DescribeWindow(IntPtr window) {
        StringBuilder className = new StringBuilder(128);
        StringBuilder title = new StringBuilder(1024);
        GetClassName(window, className, className.Capacity);
        GetWindowTextW(window, title, title.Capacity);
        uint processId;
        GetWindowThreadProcessId(window, out processId);
        IntPtr owner = GetWindow(window, 4);
        return new [] {
            window.ToInt64().ToString(System.Globalization.CultureInfo.InvariantCulture),
            owner.ToInt64().ToString(System.Globalization.CultureInfo.InvariantCulture),
            processId.ToString(System.Globalization.CultureInfo.InvariantCulture),
            className.ToString(), title.ToString(), IsWindowVisible(window) ? "true" : "false"
        };
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct GuiThreadSnapshot {
        public uint Size, Flags;
        public IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret;
        public Rect CaretRect;
    }
    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool GetGUIThreadInfo(uint thread, ref GuiThreadSnapshot info);
    [DllImport("user32.dll")]
    private static extern int GetDlgCtrlID(IntPtr window);
    public static long[] ReadGuiThreadSnapshot(IntPtr mainWindow, uint expectedProcessId) {
        uint processId;
        uint thread = GetWindowThreadProcessId(mainWindow, out processId);
        if (thread == 0 || processId != expectedProcessId)
            throw new InvalidOperationException("GUI thread target differs from bound application.");
        GuiThreadSnapshot info = new GuiThreadSnapshot();
        info.Size = (uint)Marshal.SizeOf(typeof(GuiThreadSnapshot));
        if (!GetGUIThreadInfo(thread, ref info)) throw new Win32Exception(Marshal.GetLastWin32Error());
        if (info.Focus == IntPtr.Zero || GetWindowThreadProcessId(info.Focus, out processId) == 0
            || processId != expectedProcessId || GetAncestor(info.Focus, 2) != mainWindow)
            throw new InvalidOperationException("Native focus is outside the bound main window.");
        return new [] { info.Focus.ToInt64(), info.Capture.ToInt64(), (long)GetDlgCtrlID(info.Focus) };
    }

    public static int[] TryReadScrollInfo(IntPtr window, int bar) {
        NativeScrollInfo info = new NativeScrollInfo();
        info.Size = (uint)Marshal.SizeOf(typeof(NativeScrollInfo));
        info.Mask = 0x17;
        if (!GetScrollInfo(window, bar, ref info)) return null;
        return new [] { info.Minimum, info.Maximum, (int)info.Page, info.Position, info.TrackPosition };
    }

    public static int[] SetListHorizontalViewport(IntPtr window, uint expectedProcessId) {
        uint processId;
        StringBuilder className = new StringBuilder(128);
        if (GetWindowThreadProcessId(window, out processId) == 0 || processId != expectedProcessId
            || GetClassName(window, className, className.Capacity) == 0
            || className.ToString() != "SysListView32")
            throw new InvalidOperationException("Viewport target differs from bound native ListView.");
        int[] before = TryReadScrollInfo(window, 0);
        if (before == null || before[2] <= 0)
            throw new InvalidOperationException("Native horizontal viewport is unavailable.");
        long available = (long)before[1] - before[0] - before[2] + 1;
        if (available <= 0) throw new InvalidOperationException("Native ListView has no horizontal overflow.");
        int requested = checked((int)(before[0] + (available * 45 + 50) / 100));
        // Normalize the path as well as its endpoint: native XOR focus chrome
        // cannot be copied through differing small scroll deltas consistently.
        int resetDelta = checked(before[0] - before[3]);
        if (resetDelta != 0) {
            IntPtr resetResult;
            if (SendMessageTimeoutW(window, 0x1014, new IntPtr(resetDelta), IntPtr.Zero,
                    3, 500, out resetResult) == IntPtr.Zero || resetResult == IntPtr.Zero)
                throw new InvalidOperationException("Native ListView viewport reset failed.");
        }
        int[] reset = TryReadScrollInfo(window, 0);
        if (reset == null || reset[0] != before[0] || reset[1] != before[1]
            || reset[2] != before[2] || reset[3] != before[0] || reset[4] != before[0])
            throw new InvalidOperationException("Native ListView viewport reset did not settle exactly.");
        int delta = checked(requested - reset[3]);
        if (delta != 0) {
            IntPtr result;
            // LVM_SCROLL uses scalar pixel deltas in report view; no remote pointer is passed.
            if (SendMessageTimeoutW(window, 0x1014, new IntPtr(delta), IntPtr.Zero,
                    3, 500, out result) == IntPtr.Zero || result == IntPtr.Zero)
                throw new InvalidOperationException("Native ListView viewport request failed.");
        }
        int[] after = TryReadScrollInfo(window, 0);
        if (after == null || after[0] != before[0] || after[1] != before[1]
            || after[2] != before[2] || after[3] != requested || after[4] != requested)
            throw new InvalidOperationException("Native ListView viewport did not settle exactly.");
        return new [] { requested, after[3] };
    }
    public static IntPtr ReadBoundListHeader(IntPtr list, uint expectedProcessId) {
        uint processId;
        IntPtr header;
        if (GetWindowThreadProcessId(list, out processId) == 0 || processId != expectedProcessId
            || SendMessageTimeoutW(list, 0x101F, IntPtr.Zero, IntPtr.Zero, 3, 500, out header) == IntPtr.Zero
            || header == IntPtr.Zero || GetAncestor(header, 1) != list
            || GetWindowThreadProcessId(header, out processId) == 0 || processId != expectedProcessId)
            throw new InvalidOperationException("Native header is outside the bound ListView.");
        StringBuilder className = new StringBuilder(128);
        if (GetClassName(header, className, className.Capacity) == 0 || className.ToString() != "SysHeader32")
            throw new InvalidOperationException("Native ListView header class differs.");
        return header;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct UiColor { public byte A, R, G, B; }
    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    private delegate int ReadUiColor(IntPtr instance, int colorType, out UiColor color);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    private delegate int QueryUiInterface(IntPtr instance, ref Guid iid, out IntPtr value);
    [DllImport("combase.dll")]
    private static extern int RoInitialize(uint initType);
    [DllImport("combase.dll")]
    private static extern void RoUninitialize();
    [DllImport("combase.dll", CharSet = CharSet.Unicode)]
    private static extern int WindowsCreateString(string source, uint length, out IntPtr value);
    [DllImport("combase.dll")]
    private static extern int WindowsDeleteString(IntPtr value);
    [DllImport("combase.dll")]
    private static extern int RoActivateInstance(IntPtr classId, out IntPtr instance);
    public static byte[] ReadSystemForegroundColor() {
        int initialized = RoInitialize(1);
        if (initialized < 0 && initialized != unchecked((int)0x80010106))
            Marshal.ThrowExceptionForHR(initialized);
        IntPtr classId = IntPtr.Zero, instance = IntPtr.Zero, settings = IntPtr.Zero;
        try {
            const string runtimeClass = "Windows.UI.ViewManagement.UISettings";
            int result = WindowsCreateString(runtimeClass, (uint)runtimeClass.Length, out classId);
            if (result < 0) Marshal.ThrowExceptionForHR(result);
            result = RoActivateInstance(classId, out instance);
            if (result < 0) Marshal.ThrowExceptionForHR(result);
            Guid iid = new Guid("03021be4-5254-4781-8194-5168f7d06d7b");
            var query = (QueryUiInterface)Marshal.GetDelegateForFunctionPointer(
                Marshal.ReadIntPtr(Marshal.ReadIntPtr(instance)), typeof(QueryUiInterface));
            result = query(instance, ref iid, out settings);
            if (result < 0) Marshal.ThrowExceptionForHR(result);
            // IUISettings3 inherits IInspectable; GetColorValue is its first method.
            IntPtr method = Marshal.ReadIntPtr(Marshal.ReadIntPtr(settings), 6 * IntPtr.Size);
            var read = (ReadUiColor)Marshal.GetDelegateForFunctionPointer(method, typeof(ReadUiColor));
            UiColor color;
            result = read(settings, 1, out color); // UIColorType.Foreground
            if (result < 0) Marshal.ThrowExceptionForHR(result);
            return new [] { color.A, color.R, color.G, color.B };
        }
        finally {
            if (settings != IntPtr.Zero) Marshal.Release(settings);
            if (instance != IntPtr.Zero) Marshal.Release(instance);
            if (classId != IntPtr.Zero) WindowsDeleteString(classId);
            if (initialized >= 0) RoUninitialize();
        }
    }
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, IntPtr wParam,
        StringBuilder lParam, uint flags, uint timeout, out IntPtr result);
    public static string ReadBoundStaticText(IntPtr control, IntPtr dialog, uint expectedProcessId) {
        uint processId;
        StringBuilder className = new StringBuilder(128);
        if (GetWindowThreadProcessId(control, out processId) == 0 || processId != expectedProcessId
            || GetAncestor(control, 1) != dialog || GetDlgCtrlID(control) != 1002
            || GetClassName(control, className, className.Capacity) == 0
            || !String.Equals(className.ToString(), "Static", StringComparison.OrdinalIgnoreCase))
            throw new InvalidOperationException("Text target differs from bound prompt STATIC.");
        StringBuilder text = new StringBuilder(256);
        IntPtr result;
        // WM_GETTEXT is below WM_USER, so Windows marshals its text buffer cross-process.
        if (SendMessageTimeoutW(control, 0x000D, new IntPtr(text.Capacity), text, 3, 500, out result) == IntPtr.Zero
            || result.ToInt64() <= 0 || result.ToInt64() >= text.Capacity || result.ToInt64() != text.Length)
            throw new InvalidOperationException("Bound prompt STATIC text query failed.");
        return text.ToString();
    }

    [DllImport("user32.dll", SetLastError = true)]
    private static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, IntPtr wParam,
        out Rect area, uint flags, uint timeout, out IntPtr result);

    private static int EditCharacterPosition(IntPtr edit, int index) {
        // EM_POSFROMCHAR returns two signed coordinates for a standard Edit.
        IntPtr result;
        if (SendMessageTimeoutW(edit, 0x00D6, new IntPtr(index), IntPtr.Zero, 3, 500, out result) == IntPtr.Zero
            || unchecked((int)result.ToInt64()) == -1)
            throw new InvalidOperationException("Cannot locate Apply revision text.");
        return unchecked((int)result.ToInt64());
    }

    private static bool VisibleEditCharacter(Rect client, Rect format, int position, int lineHeight) {
        int x = unchecked((short)position);
        int y = position >> 16;
        return lineHeight > 0 && x >= Math.Max(client.Left, format.Left)
            && x < Math.Min(client.Right, format.Right) && y >= Math.Max(client.Top, format.Top)
            && y + lineHeight <= Math.Min(client.Bottom, format.Bottom);
    }

    public static string ReadVisibleApplyEnding(IntPtr edit, IntPtr dialog, uint expectedProcessId, string document) {
        uint processId;
        StringBuilder className = new StringBuilder(128);
        if (GetWindowThreadProcessId(edit, out processId) == 0 || processId != expectedProcessId
            || GetParent(edit) != dialog || GetDlgCtrlID(edit) != 1104
            || GetClassName(edit, className, className.Capacity) == 0
            || !String.Equals(className.ToString(), "Edit", StringComparison.OrdinalIgnoreCase))
            throw new InvalidOperationException("Apply preview edit binding changed.");
        // The UIA Document provider can reject GetVisibleRanges after scrolling.
        // Bind native UTF-16 offsets to the complete read-only UIA document.
        StringBuilder buffer = new StringBuilder(32769);
        IntPtr result;
        if (SendMessageTimeoutW(edit, 0x000D, new IntPtr(buffer.Capacity), buffer, 3, 500, out result) == IntPtr.Zero
            || result.ToInt64() != buffer.Length || buffer.Length == 0)
            throw new InvalidOperationException("Apply preview text read failed.");
        string text = buffer.ToString();
        if (!String.Equals(text.Replace("\r\n", "\n"), document, StringComparison.Ordinal))
            throw new InvalidOperationException("Native Apply preview differs from its accessible document.");
        Rect client;
        if (!GetClientRect(edit, out client)) throw new Win32Exception(Marshal.GetLastWin32Error());
        // EM_GETRECT identifies the inset formatting area, excluding blank padding.
        Rect format;
        if (SendMessageTimeoutW(edit, 0x00B2, IntPtr.Zero, out format, 3, 500, out result) == IntPtr.Zero)
            throw new InvalidOperationException("Cannot measure Apply preview formatting rectangle.");
        int start = text.LastIndexOf('\n') + 1;
        if (start < 3 || start == text.Length || text.Length - start > 128 || text[start - 2] != '\r')
            throw new InvalidOperationException("Invalid Apply revision line.");
        // The preceding fingerprint and the final revision use the same native font.
        int previous = EditCharacterPosition(edit, start - 3);
        int first = EditCharacterPosition(edit, start);
        int lineHeight = (first >> 16) - (previous >> 16);
        for (int index = start; index < text.Length; index++) {
            int position = index == start ? first : EditCharacterPosition(edit, index);
            if (!VisibleEditCharacter(client, format, position, lineHeight))
                throw new InvalidOperationException("Apply revision text is outside the preview.");
        }
        return text.Substring(start);
    }

    public static int[] TryReadScrollBarBounds(IntPtr window, int bar) {
        NativeScrollBarInfo info = new NativeScrollBarInfo {
            Size = (uint)Marshal.SizeOf(typeof(NativeScrollBarInfo)),
            States = new uint[6]
        };
        if (!GetScrollBarInfo(window, bar == 0 ? -6 : -5, ref info)) return null;
        return new [] { info.Bounds.Left, info.Bounds.Top, info.Bounds.Right, info.Bounds.Bottom,
            info.ThumbTop, info.ThumbBottom, checked((int)info.States[0]) };
    }

    public static int[] ReadScrollBarComponents(IntPtr window, int bar) {
        if (bar != 0 && bar != 1) throw new ArgumentException("Invalid scrollbar axis.");
        NativeScrollBarInfo info = new NativeScrollBarInfo {
            Size = (uint)Marshal.SizeOf(typeof(NativeScrollBarInfo)), States = new uint[6]
        };
        if (!GetScrollBarInfo(window, bar == 0 ? -6 : -5, ref info))
            throw new Win32Exception(Marshal.GetLastWin32Error());
        return new [] { info.Bounds.Left, info.Bounds.Top, info.Bounds.Right, info.Bounds.Bottom,
            info.LineButtonSize, info.ThumbTop, info.ThumbBottom,
            checked((int)info.States[0]), checked((int)info.States[1]),
            checked((int)info.States[2]), checked((int)info.States[3]),
            checked((int)info.States[4]), checked((int)info.States[5]) };
    }

    public static WindowMeasurement[] ReadProcessTopLevelWindows(uint expectedProcessId) {
        List<WindowMeasurement> windows = new List<WindowMeasurement>();
        EnumerateWindowsChecked(delegate(IntPtr window, IntPtr parameter) {
            uint processId;
            GetWindowThreadProcessId(window, out processId);
            if (processId != expectedProcessId) return true;
            Rect rect;
            if (!GetWindowRect(window, out rect)) throw new Win32Exception(Marshal.GetLastWin32Error());
            string[] description = DescribeWindow(window);
            windows.Add(new WindowMeasurement {
                Handle = window.ToInt64(), Owner = Int64.Parse(description[1]), ProcessId = processId,
                ClassName = description[3], Title = description[4], Visible = description[5] == "true",
                Left = rect.Left, Top = rect.Top, Right = rect.Right, Bottom = rect.Bottom
            });
            if (windows.Count > 128) throw new InvalidOperationException("Process window inventory exceeded its bound.");
            return true;
        });
        return windows.ToArray();
    }

    public static long ReadListViewTooltip(IntPtr listView) {
        return SendMessageW(listView, 0x104E, IntPtr.Zero, IntPtr.Zero).ToInt64();
    }

    public static int ReadListViewColumnWidth(IntPtr listView, int column) {
        return checked((int)SendMessageW(listView, 0x101D, new IntPtr(column), IntPtr.Zero).ToInt64());
    }

    private static void AssertBoundListView(IntPtr listView, uint expectedProcessId) {
        uint processId;
        StringBuilder className = new StringBuilder(128);
        if (GetWindowThreadProcessId(listView, out processId) == 0 || processId != expectedProcessId
            || GetClassName(listView, className, className.Capacity) == 0
            || className.ToString() != "SysListView32")
            throw new InvalidOperationException("Native ListView query target differs from bound application.");
    }

    public static int ReadBoundListViewTopIndex(IntPtr listView, uint expectedProcessId) {
        AssertBoundListView(listView, expectedProcessId);
        IntPtr result;
        if (SendMessageTimeoutW(listView, 0x1027, IntPtr.Zero, IntPtr.Zero, 3, 500, out result) == IntPtr.Zero)
            throw new InvalidOperationException("Bound ListView top index query timed out.");
        return checked((int)result.ToInt64());
    }

    public static int[] ReadBoundListViewClientBounds(IntPtr listView, uint expectedProcessId) {
        AssertBoundListView(listView, expectedProcessId);
        Rect client;
        Point origin = new Point();
        if (!GetClientRect(listView, out client) || !ClientToScreen(listView, ref origin)
            || client.Left != 0 || client.Top != 0 || client.Right <= 0 || client.Bottom <= 0)
            throw new InvalidOperationException("Bound ListView client geometry is invalid.");
        return new [] { origin.X, origin.Y, checked(origin.X + client.Right), checked(origin.Y + client.Bottom) };
    }

    public static int[] ReadBoundHeaderColumnOrder(IntPtr listView, uint expectedProcessId) {
        AssertBoundListView(listView, expectedProcessId);
        IntPtr header = ReadBoundListHeader(listView, expectedProcessId);
        IntPtr result;
        if (SendMessageTimeoutW(header, 0x1200, IntPtr.Zero, IntPtr.Zero, 3, 500, out result) == IntPtr.Zero
            || result.ToInt64() != 8)
            throw new InvalidOperationException("Bound ListView header does not have eight columns.");
        int[] order = new int[8];
        HashSet<int> seen = new HashSet<int>();
        for (int position = 0; position < order.Length; position++) {
            if (SendMessageTimeoutW(header, 0x120F, new IntPtr(position), IntPtr.Zero, 3, 500, out result) == IntPtr.Zero)
                throw new InvalidOperationException("Bound ListView header order query timed out.");
            int index = checked((int)result.ToInt64());
            if (index < 0 || index >= order.Length || !seen.Add(index))
                throw new InvalidOperationException("Bound ListView header order is invalid.");
            order[position] = index;
        }
        return order;
    }



    public static string OsVersion() {
        RTL_OSVERSIONINFOEX value = new RTL_OSVERSIONINFOEX();
        value.size = (uint)Marshal.SizeOf(typeof(RTL_OSVERSIONINFOEX));
        int status = RtlGetVersion(ref value);
        if (status != 0) { throw new Win32Exception(status); }
        return value.major + "." + value.minor + "." + value.build;
    }
}

public sealed class DarkReNamerPerformanceSample {
    public string Phase { get; set; }
    public long ElapsedMs { get; set; }
    public long CpuMs { get; set; }
    public long PrivateBytes { get; set; }
    public long WorkingSetBytes { get; set; }
    public int Threads { get; set; }
    public int Handles { get; set; }
    public uint GdiObjects { get; set; }
    public double UiResponseMs { get; set; }
    public double ResourceCollectionMs { get; set; }
    public double SampleGapMs { get; set; }
    public string ProbeStatus { get; set; }
    public int ProbeErrorCode { get; set; }
    public long ProbeBeginTicks { get; set; }
    public long ProbeEndTicks { get; set; }
    public uint ProcessId { get; set; }
    public long ProcessStartUtcTicks { get; set; }
    public long BoundMainHandle { get; set; }
    public uint MainThreadId { get; set; }
    public string MainClass { get; set; }
    public bool MainEnabled { get; set; }
    public bool MainEnabledBefore { get; set; }
    public long OwnedPopupHandle { get; set; }
    public long OwnedPopupHandleBefore { get; set; }
    public uint OwnedPopupThreadId { get; set; }
    public uint OwnedPopupThreadIdBefore { get; set; }
    public string OwnedPopupClass { get; set; }
    public string OwnedPopupClassBefore { get; set; }
    public DarkReNamerPopupDiagnostic PopupBeforeDiagnostic { get; set; }
    public DarkReNamerPopupDiagnostic PopupAfterDiagnostic { get; set; }
}

// Observer-only bounded sampler. It does not inject a thread into the product.
public sealed class DarkReNamerPopupDiagnostic {
    public string Stage { get; set; }
    public long BeginTicks { get; set; }
    public long EndTicks { get; set; }
    public long RawPopupHandle { get; set; }
    public long AcceptedPopupHandle { get; set; }
    public string PopupLookup { get; set; }
    public uint PopupProcessId { get; set; }
    public uint PopupThreadId { get; set; }
    public string ThreadLookup { get; set; }
    public int? ThreadLookupError { get; set; }
    public string PopupClass { get; set; }
    public string ClassLookup { get; set; }
    public int? ClassLookupError { get; set; }
    public bool PopupVisible { get; set; }
    public bool MainEnabledAtLookup { get; set; }
    public string VisibilityLookup { get; set; }
    public long DirectOwner { get; set; }
    public string OwnerLookup { get; set; }
    public int? OwnerLookupError { get; set; }
    public long[] OwnerChain { get; set; }
    public string OwnerChainLookup { get; set; }
    public int? OwnerChainLookupError { get; set; }
    public string Disposition { get; set; }
    public string[] ObservedPredicates { get; set; }
    public string[] FailedPredicates { get; set; }
}

public sealed class DarkReNamerMainDiagnostic {
    public long Handle { get; set; }
    public uint ProcessId { get; set; }
    public long ProcessStartUtcTicks { get; set; }
    public uint ThreadId { get; set; }
    public string Class { get; set; }
    public bool Enabled { get; set; }
    public string Lookup { get; set; }
    public int? ThreadLookupError { get; set; }
    public int? ClassLookupError { get; set; }
}

public sealed class DarkReNamerSamplerFailure {
    public int SchemaVersion { get; set; }
    public string Phase { get; set; }
    public string ErrorType { get; set; }
    public string Message { get; set; }
    public long SampleBeginTicks { get; set; }
    public long SampleEndTicks { get; set; }
    public long ProbeBeginTicks { get; set; }
    public long ProbeEndTicks { get; set; }
    public int? ProbeErrorCode { get; set; }
    public long QpcFrequency { get; set; }
    public DarkReNamerMainDiagnostic MainBefore { get; set; }
    public DarkReNamerMainDiagnostic MainAfter { get; set; }
    public DarkReNamerPopupDiagnostic PopupBefore { get; set; }
    public DarkReNamerPopupDiagnostic PopupAfter { get; set; }
}

public sealed class DarkReNamerPerformanceSampler : IDisposable {
    [DllImport("user32.dll", SetLastError=true)]
    private static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
    [DllImport("user32.dll", EntryPoint="GetClassNameW", CharSet=CharSet.Unicode,
        ExactSpelling=true, SetLastError=true)]
    private static extern int GetClassNameW(IntPtr window, System.Text.StringBuilder text, int capacity);
    [DllImport("user32.dll", SetLastError=true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool IsWindowEnabled(IntPtr window);
    [DllImport("user32.dll", SetLastError=true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll", SetLastError=true)]
    private static extern IntPtr GetLastActivePopup(IntPtr window);
    [DllImport("user32.dll", SetLastError=true)]
    private static extern IntPtr GetWindow(IntPtr window, uint command);
    [DllImport("user32.dll", SetLastError=true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool ShowWindowAsync(IntPtr window, int command);
    [DllImport("user32.dll", SetLastError=true)]
    private static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, IntPtr wParam,
        IntPtr lParam, uint flags, uint timeoutMs, out IntPtr result);
    [DllImport("user32.dll", SetLastError=true)]
    private static extern uint GetGuiResources(IntPtr process, uint flags);
    [DllImport("kernel32.dll", EntryPoint="SetLastError")]
    private static extern void SetLastErrorNative(uint code);
    private readonly System.Diagnostics.Process process;
    private readonly IntPtr window;
    private readonly long startTicks;
    private readonly uint mainThreadId;
    private readonly string mainClass;
    private readonly System.Diagnostics.Stopwatch watch;
    private readonly System.Threading.Timer timer;
    private readonly int maximumMilliseconds;
    private readonly int maximumSamples;
    private readonly bool failOnBudget;
    private readonly object gate = new object();
    private readonly List<DarkReNamerPerformanceSample> samples = new List<DarkReNamerPerformanceSample>();
    private string failure;
    private DarkReNamerSamplerFailure failureDiagnostic;
    private string phase = "empty-idle";
    private long previousSampleTicks;
    private bool stopped;
    private bool timerDisposed;

    public static string ClassifyProbe(bool responsive, int errorCode) {
        return responsive ? "success" : errorCode == 1460 ? "timeout" : "failure_unknown";
    }

    public long SetBoundCustomPromptVisibility(IntPtr prompt, bool visible, int maximumMilliseconds) {
        if (prompt == IntPtr.Zero || prompt == window || maximumMilliseconds < 1 ||
            maximumMilliseconds > 5000)
            throw new InvalidOperationException("Custom prompt visibility request is unbounded.");
        CheckBoundCustomPrompt(prompt, false);
        if (!ShowWindowAsync(prompt, visible ? 8 : 0))
            throw new InvalidOperationException("Custom prompt visibility request failed.");
        long deadline = System.Diagnostics.Stopwatch.GetTimestamp() +
            maximumMilliseconds * System.Diagnostics.Stopwatch.Frequency / 1000;
        do {
            CheckBoundCustomPrompt(prompt, false);
            if (IsWindowVisible(prompt) == visible) {
                CheckBoundCustomPrompt(prompt, true);
                return System.Diagnostics.Stopwatch.GetTimestamp();
            }
            System.Threading.Thread.Sleep(20);
        } while (System.Diagnostics.Stopwatch.GetTimestamp() < deadline);
        throw new InvalidOperationException("Custom prompt visibility request timed out.");
    }

    private void CheckBoundCustomPrompt(IntPtr prompt, bool requireLastActive) {
        lock (gate) {
            var main = CaptureMain();
            uint promptPid;
            uint thread = GetWindowThreadProcessId(prompt, out promptPid);
            var name = new System.Text.StringBuilder(128);
            int length = GetClassNameW(prompt, name, name.Capacity);
            if (main.Lookup != "complete" || main.ProcessId != (uint)process.Id ||
                main.ProcessStartUtcTicks != startTicks || main.ThreadId != mainThreadId ||
                main.Class != mainClass || main.Enabled || thread != mainThreadId ||
                promptPid != (uint)process.Id || length == 0 ||
                name.ToString() != "DarkReNamerInputWindow" || GetWindow(prompt, 4) != window ||
                (requireLastActive && GetLastActivePopup(window) != prompt))
                throw new InvalidOperationException("Controlled custom prompt identity changed.");
        }
    }

    private DarkReNamerMainDiagnostic CaptureMain() {
        var result = new DarkReNamerMainDiagnostic {
            Handle = window.ToInt64(), ProcessId = (uint)process.Id,
            ProcessStartUtcTicks = startTicks, Lookup = "unavailable", Class = ""
        };
        try {
            process.Refresh();
            if (process.HasExited) { result.Lookup = "process-exited"; return result; }
            result.ProcessStartUtcTicks = process.StartTime.ToUniversalTime().Ticks;
            uint pid;
            SetLastErrorNative(0);
            result.ThreadId = GetWindowThreadProcessId(window, out pid);
            result.ProcessId = pid;
            if (result.ThreadId == 0) {
                result.ThreadLookupError = Marshal.GetLastWin32Error();
                result.Lookup = "thread-failed";
                return result;
            }
            var name = new System.Text.StringBuilder(128);
            SetLastErrorNative(0);
            if (GetClassNameW(window, name, name.Capacity) == 0) {
                result.ClassLookupError = Marshal.GetLastWin32Error();
                result.Lookup = "class-failed";
                return result;
            }
            result.Class = name.ToString();
            result.Enabled = IsWindowEnabled(window);
            result.Lookup = "complete";
        } catch (Exception error) {
            result.Lookup = "managed-" + error.GetType().Name;
        }
        return result;
    }

    private IntPtr ReadOwnedPopup(bool mainEnabled, string stage,
                                  DarkReNamerSamplerFailure sampleDiagnostic,
                                  out uint popupThread, out string popupClass,
                                  out DarkReNamerPopupDiagnostic diagnostic) {
        diagnostic = new DarkReNamerPopupDiagnostic {
            Stage = stage, BeginTicks = System.Diagnostics.Stopwatch.GetTimestamp(),
            MainEnabledAtLookup = mainEnabled,
            ThreadLookup = "not-run", ClassLookup = "not-run", OwnerLookup = "not-run",
            VisibilityLookup = "not-run", OwnerChainLookup = "not-run",
            PopupClass = "", OwnerChain = new long[0], Disposition = "unavailable",
            ObservedPredicates = new string[0], FailedPredicates = new string[0]
        };
        IntPtr popup = GetLastActivePopup(window);
        diagnostic.RawPopupHandle = popup.ToInt64();
        diagnostic.PopupLookup = popup == IntPtr.Zero ? "zero" : popup == window ? "main" : "popup";
        popupThread = 0;
        popupClass = "";
        var faults = new List<string>();
        // GetLastActivePopup and IsWindowVisible do not define a last-error result.
        bool knownHiddenInactive = false;
        if (popup == IntPtr.Zero) {
            faults.Add("popup-zero");
        } else if (popup != window) {
            diagnostic.PopupVisible = IsWindowVisible(popup);
            diagnostic.VisibilityLookup = diagnostic.PopupVisible ? "visible" : "hidden";
            uint popupPid = 0;
            SetLastErrorNative(0);
            popupThread = GetWindowThreadProcessId(popup, out popupPid);
            diagnostic.PopupThreadId = popupThread;
            diagnostic.PopupProcessId = popupPid;
            diagnostic.ThreadLookup = popupThread == 0 ? "failed" : "complete";
            if (popupThread == 0) { diagnostic.ThreadLookupError = Marshal.GetLastWin32Error(); faults.Add("thread-lookup"); }
            SetLastErrorNative(0);
            IntPtr owner = GetWindow(popup, 4);
            int? ownerNullError = owner == IntPtr.Zero ? (int?)Marshal.GetLastWin32Error() : null;
            diagnostic.DirectOwner = owner.ToInt64();
            diagnostic.OwnerLookupError = ownerNullError;
            // A null owner can be ordinary absence even when an error code is set.
            diagnostic.OwnerLookup = owner == IntPtr.Zero ?
                (ownerNullError == 0 ? "none" : "null-with-error") : "returned";
            var chain = new List<long>();
            var seen = new HashSet<long>();
            IntPtr current = owner;
            while (current != IntPtr.Zero && chain.Count < 8 && seen.Add(current.ToInt64())) {
                chain.Add(current.ToInt64());
                if (current == window) break;
                SetLastErrorNative(0);
                current = GetWindow(current, 4);
                if (current == IntPtr.Zero)
                    diagnostic.OwnerChainLookupError = Marshal.GetLastWin32Error();
            }
            diagnostic.OwnerChain = chain.ToArray();
            diagnostic.OwnerChainLookup = current == window ? "main-reached" :
                current != IntPtr.Zero && chain.Count >= 8 ? "limit" :
                current != IntPtr.Zero ? "cycle" : "ended";
            var popupName = new System.Text.StringBuilder(128);
            SetLastErrorNative(0);
            int classLength = GetClassNameW(popup, popupName, popupName.Capacity);
            diagnostic.ClassLookup = classLength == 0 ? "failed" : "complete";
            if (classLength == 0) { diagnostic.ClassLookupError = Marshal.GetLastWin32Error(); faults.Add("class-lookup"); }
            diagnostic.PopupClass = popupName.ToString();
            if (classLength != 0) popupClass = diagnostic.PopupClass;
            if (popupThread != mainThreadId) faults.Add("thread-mismatch");
            if (popupPid != (uint)process.Id) faults.Add("process-mismatch");
            if (owner != window) faults.Add("direct-owner-mismatch");
            if (!diagnostic.PopupVisible) faults.Add("hidden");
            if (classLength == 0) faults.Add("class-unavailable");
            // A bound hidden dialog is inactive at this instant; it is not an active probe target.
            knownHiddenInactive = !mainEnabled && faults.Count == 1 && faults[0] == "hidden" &&
                diagnostic.ThreadLookup == "complete" && diagnostic.ClassLookup == "complete" &&
                (diagnostic.PopupClass == "#32770" ||
                 diagnostic.PopupClass == "DarkReNamerInputWindow") &&
                diagnostic.OwnerLookup == "returned" &&
                chain.Count == 1 && chain[0] == window.ToInt64();
            if ((!diagnostic.PopupVisible && mainEnabled) || knownHiddenInactive) {
                popup = window;
                popupThread = 0;
                popupClass = "";
            }
        }
        diagnostic.AcceptedPopupHandle = popup == window ? 0 : popup.ToInt64();
        diagnostic.ObservedPredicates = faults.ToArray();
        diagnostic.Disposition = diagnostic.PopupLookup == "zero" ? "unavailable" :
            knownHiddenInactive ? "owned-hidden-inactive" :
            popup == window && diagnostic.PopupLookup == "popup" ? "inactive-ignored" :
            popup == window ? "main" : faults.Count == 0 ? "owned-popup" : "rejected";
        diagnostic.FailedPredicates = diagnostic.Disposition == "rejected" ||
            diagnostic.Disposition == "unavailable" ? faults.ToArray() : new string[0];
        diagnostic.EndTicks = System.Diagnostics.Stopwatch.GetTimestamp();
        if (stage == "before-probe") sampleDiagnostic.PopupBefore = diagnostic;
        else sampleDiagnostic.PopupAfter = diagnostic;
        if (diagnostic.Disposition == "unavailable")
            throw new InvalidOperationException("Sampler owned popup state is unavailable.");
        if (diagnostic.Disposition == "rejected")
            throw new InvalidOperationException("Sampler active owned popup identity changed.");
        // A disabled owner can briefly have no active popup during modal creation/retirement.
        // Preserve that observed transition; it is not evidence of a modal throughout the probe.
        return popup == window ? IntPtr.Zero : popup;
    }

    public DarkReNamerPerformanceSampler(System.Diagnostics.Process ownedProcess, IntPtr ownedWindow)
        : this(ownedProcess, ownedWindow, 600000, 3000) { }
    public DarkReNamerPerformanceSampler(System.Diagnostics.Process ownedProcess, IntPtr ownedWindow,
                                         int maximumMilliseconds, int maximumSamples) {
        if (ownedProcess == null || ownedWindow == IntPtr.Zero) throw new ArgumentException("Missing owned target.");
        if (maximumMilliseconds < 1000 || maximumMilliseconds > 600000 ||
            maximumSamples < 1 || maximumSamples > 3000)
            throw new ArgumentOutOfRangeException("Sampler bounds are invalid.");
        uint pid;
        uint thread = GetWindowThreadProcessId(ownedWindow, out pid);
        if (thread == 0 || pid != (uint)ownedProcess.Id)
            throw new InvalidOperationException("Sampler HWND does not belong to the owned process.");
        var className = new System.Text.StringBuilder(128);
        if (GetClassNameW(ownedWindow, className, className.Capacity) == 0)
            throw new InvalidOperationException("Sampler main window class is unavailable.");
        mainThreadId = thread; mainClass = className.ToString();
        process = ownedProcess; window = ownedWindow; startTicks = process.StartTime.ToUniversalTime().Ticks;
        this.maximumMilliseconds = maximumMilliseconds;
        this.maximumSamples = maximumSamples;
        failOnBudget = maximumMilliseconds != 600000 || maximumSamples != 3000;
        watch = System.Diagnostics.Stopwatch.StartNew();
        timer = new System.Threading.Timer(Sample, null, 0, 200);
    }
    private void Sample(object ignored) {
        if (!System.Threading.Monitor.TryEnter(gate)) return;
        var diagnostic = new DarkReNamerSamplerFailure {
            SchemaVersion = 3, Phase = phase,
            SampleBeginTicks = System.Diagnostics.Stopwatch.GetTimestamp(),
            QpcFrequency = System.Diagnostics.Stopwatch.Frequency
        };
        try {
            if (stopped) return;
            if (samples.Count >= maximumSamples || watch.ElapsedMilliseconds > maximumMilliseconds) {
                if (!failOnBudget) return;
                throw new InvalidOperationException("Sampler observation budget exhausted.");
            }
            diagnostic.MainBefore = CaptureMain();
            process.Refresh();
            uint pid;
            uint thread = GetWindowThreadProcessId(window, out pid);
            var className = new System.Text.StringBuilder(128);
            if (process.HasExited || process.StartTime.ToUniversalTime().Ticks != startTicks ||
                thread != mainThreadId || pid != (uint)process.Id ||
                GetClassNameW(window, className, className.Capacity) == 0 ||
                className.ToString() != mainClass)
                throw new InvalidOperationException("Sampler target identity changed.");
            bool mainEnabledBefore = IsWindowEnabled(window);
            uint popupThreadBefore;
            string popupClassBefore;
            DarkReNamerPopupDiagnostic popupBeforeDiagnostic;
            IntPtr popupBefore = ReadOwnedPopup(mainEnabledBefore, "before-probe", diagnostic, out popupThreadBefore,
                                                 out popupClassBefore, out popupBeforeDiagnostic);
            IntPtr result;
            SetLastErrorNative(0);
            long begun = System.Diagnostics.Stopwatch.GetTimestamp();
            diagnostic.ProbeBeginTicks = begun;
            bool responsive = SendMessageTimeoutW(window, 0, IntPtr.Zero, IntPtr.Zero, 3, 50, out result) != IntPtr.Zero;
            long probeEnded = System.Diagnostics.Stopwatch.GetTimestamp();
            diagnostic.ProbeEndTicks = probeEnded;
            // SetLastError=true cached this call's native error; QPC does not replace that cache.
            int probeError = responsive ? 0 : Marshal.GetLastWin32Error();
            diagnostic.ProbeErrorCode = probeError;
            string probeStatus = ClassifyProbe(responsive, probeError);
            if (probeStatus == "failure_unknown")
                throw new InvalidOperationException("Sampler probe returned an unknown failure.");
            bool mainEnabled = IsWindowEnabled(window);
            uint popupThread;
            string popupClass;
            DarkReNamerPopupDiagnostic popupDiagnostic;
            IntPtr popup = ReadOwnedPopup(mainEnabled, "after-probe", diagnostic, out popupThread,
                                          out popupClass, out popupDiagnostic);
            diagnostic.MainAfter = CaptureMain();
            if (diagnostic.MainAfter.Lookup != "complete" ||
                diagnostic.MainAfter.ProcessStartUtcTicks != startTicks ||
                diagnostic.MainAfter.ThreadId != mainThreadId ||
                diagnostic.MainAfter.Class != mainClass ||
                diagnostic.MainAfter.ProcessId != (uint)process.Id)
                throw new InvalidOperationException("Sampler target identity changed after probe.");
            long cpuMs = (long)process.TotalProcessorTime.TotalMilliseconds;
            long privateBytes = process.PrivateMemorySize64;
            long workingSetBytes = process.WorkingSet64;
            int threads = process.Threads.Count;
            int handles = process.HandleCount;
            uint gdiObjects = GetGuiResources(process.Handle, 0);
            long collected = System.Diagnostics.Stopwatch.GetTimestamp();
            double ticksPerMs = (double)System.Diagnostics.Stopwatch.Frequency / 1000.0;
            samples.Add(new DarkReNamerPerformanceSample {
                Phase = phase,
                ElapsedMs = watch.ElapsedMilliseconds,
                CpuMs = cpuMs, PrivateBytes = privateBytes, WorkingSetBytes = workingSetBytes,
                Threads = threads, Handles = handles, GdiObjects = gdiObjects,
                UiResponseMs = (probeEnded - begun) / ticksPerMs,
                ResourceCollectionMs = (collected - probeEnded) / ticksPerMs,
                SampleGapMs = previousSampleTicks == 0 ? 0 : (begun - previousSampleTicks) / ticksPerMs,
                ProbeStatus = probeStatus, ProbeErrorCode = probeError,
                ProbeBeginTicks = begun, ProbeEndTicks = probeEnded,
                ProcessId = (uint)process.Id, ProcessStartUtcTicks = startTicks,
                BoundMainHandle = window.ToInt64(),
                MainThreadId = mainThreadId, MainClass = mainClass,
                MainEnabledBefore = mainEnabledBefore, MainEnabled = mainEnabled,
                OwnedPopupHandleBefore = popupBefore.ToInt64(),
                OwnedPopupThreadIdBefore = popupThreadBefore, OwnedPopupClassBefore = popupClassBefore,
                OwnedPopupHandle = popup.ToInt64(),
                OwnedPopupThreadId = popupThread, OwnedPopupClass = popupClass,
                PopupBeforeDiagnostic = popupBeforeDiagnostic,
                PopupAfterDiagnostic = popupDiagnostic,
            });
            previousSampleTicks = begun;
        } catch (Exception error) {
            failure = error.GetType().Name + ": " + error.Message;
            diagnostic.ErrorType = error.GetType().Name;
            diagnostic.Message = error.Message;
            diagnostic.SampleEndTicks = System.Diagnostics.Stopwatch.GetTimestamp();
            if (diagnostic.MainAfter == null) diagnostic.MainAfter = CaptureMain();
            failureDiagnostic = diagnostic;
            stopped = true;
        }
        finally { System.Threading.Monitor.Exit(gate); }
    }
    public void SetPhase(string value) {
        if (String.IsNullOrEmpty(value) || value.Length > 64) throw new ArgumentException("Invalid sample phase.");
        lock (gate) { if (stopped) throw new InvalidOperationException("Sampler stopped."); phase = value; }
    }
    public DarkReNamerPerformanceSample[] Stop() {
        lock (gate) {
            if (!timerDisposed) {
                timer.Change(System.Threading.Timeout.Infinite, System.Threading.Timeout.Infinite);
                timer.Dispose(); timerDisposed = true;
            }
            stopped = true;
            if (failure != null) throw new InvalidOperationException("Performance sampling failed: " + failure);
            if (samples.Count == 0) throw new InvalidOperationException("Performance sampler produced no samples.");
            return samples.ToArray();
        }
    }
    public DarkReNamerPerformanceSample[] ReadStoppedSamples() {
        lock (gate) {
            if (!stopped) throw new InvalidOperationException("Sampler is still running.");
            return samples.ToArray();
        }
    }
    public DarkReNamerSamplerFailure ReadFailureDiagnostic() {
        lock (gate) {
            if (!stopped) throw new InvalidOperationException("Sampler is still running.");
            return failureDiagnostic;
        }
    }
    public void Dispose() { if (!stopped) Stop(); }
}

// Pointer-free, versioned WM_APP status query against the exact owned main HWND.
// No process memory or application object crosses this diagnostic boundary.
public sealed class DarkReNamerIconStatusSnapshot {
    public ulong Session, Generation, StatusRevision, ModelRevision;
    public uint Bootstrap, Queued, InFlight, Undrained, UnresolvedRows, Cursor;
    public uint Settled, WorkerJoined, ReconcileRows, BatchAck, DemandExhausted, DemandRemaining;
    public uint UnavailableOrRetiring;
}

public sealed class DarkReNamerGuiApplyClockFrame {
    public ulong Frequency, Revision, InitialApplyAcceptedTicks;
    public ulong ConfirmationAcceptedTicks, CancelAcceptedTicks;
    public uint CancelKind;
}

public sealed class DarkReNamerGuiImportFeedbackClockFrame {
    public ulong Frequency, Revision, ImportFeedbackTicks;
}

public sealed class DarkReNamerImportTraceFrame {
    public uint SchemaVersion, Flags, OwnerThreadId;
    public ulong Frequency, Revision, Generation, Session;
    public ulong InitialModelRevision, FinalModelRevision;
    public ulong[] Events;
}

public static class DarkReNamerIconStatusObserver {
    private const uint StatusMessage = 0x8056; // WM_APP + 0x56, version 1.
    [DllImport("user32.dll", SetLastError=true)]
    private static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
    [DllImport("user32.dll", SetLastError=true)]
    private static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, IntPtr wParam,
        IntPtr lParam, uint flags, uint timeoutMs, out IntPtr result);

    private static uint Scalar(IntPtr window, int selector) {
        IntPtr result;
        if (SendMessageTimeoutW(window, StatusMessage, new IntPtr(selector), IntPtr.Zero,
                                3, 50, out result) == IntPtr.Zero)
            throw new InvalidOperationException("Icon status query timed out or failed.");
        long value = result.ToInt64();
        if (value == -1) throw new InvalidOperationException("Icon status query is unpublished or unstable.");
        if (value < 0 || value > uint.MaxValue)
            throw new InvalidOperationException("Icon status query returned a non-scalar value.");
        return checked((uint)value);
    }

    private static ulong Pair(IntPtr window, int lowSelector) {
        uint low = Scalar(window, lowSelector);
        uint high = Scalar(window, lowSelector + 1);
        return ((ulong)high << 32) | low;
    }

    // The owner publishes a fixed latest-operation frame. Queries happen after
    // row/command discovery; they cannot turn discovery time into event time.
    public static DarkReNamerImportTraceFrame ReadImportTraceBound(
        System.Diagnostics.Process process, IntPtr window, long expectedStartUtcTicks) {
        if (process == null || window == IntPtr.Zero || process.HasExited ||
            process.StartTime.ToUniversalTime().Ticks != expectedStartUtcTicks)
            throw new InvalidOperationException("Import trace target process identity changed.");
        uint pid;
        uint thread = GetWindowThreadProcessId(window, out pid);
        if (thread == 0 || pid != (uint)process.Id)
            throw new InvalidOperationException("Import trace HWND does not belong to the owned process.");
        for (int attempt = 0; attempt < 4; attempt++) {
            ulong before = Pair(window, 41);
            DarkReNamerImportTraceFrame frame = new DarkReNamerImportTraceFrame {
                SchemaVersion = Scalar(window, 40), Frequency = Pair(window, 23),
                Generation = Pair(window, 43), Session = Pair(window, 45),
                InitialModelRevision = Pair(window, 47), FinalModelRevision = Pair(window, 49),
                Flags = Scalar(window, 51), OwnerThreadId = thread, Events = new ulong[16],
            };
            for (int index = 0; index < frame.Events.Length; index++)
                frame.Events[index] = Pair(window, 52 + 2 * index);
            ulong after = Pair(window, 41);
            if (before != after) continue;
            if (frame.SchemaVersion != 1 || (frame.Flags & ~255u) != 0 ||
                frame.Frequency == 0 || frame.Frequency != (ulong)System.Diagnostics.Stopwatch.Frequency ||
                process.HasExited || process.StartTime.ToUniversalTime().Ticks != expectedStartUtcTicks ||
                GetWindowThreadProcessId(window, out pid) != thread || pid != (uint)process.Id)
                throw new InvalidOperationException("Import trace schema, clock, or target changed during query.");
            frame.Revision = after;
            return frame;
        }
        throw new InvalidOperationException("Import trace frame changed during query.");
    }

    // Selector 22 is an additive, read-only GUI close precondition. An older
    // product returns the unpublished sentinel and cannot qualify this run.
    public static uint ReadCloseReadinessBound(
        System.Diagnostics.Process process, IntPtr window, long expectedStartUtcTicks) {
        if (process == null || window == IntPtr.Zero || process.HasExited ||
            process.StartTime.ToUniversalTime().Ticks != expectedStartUtcTicks)
            throw new InvalidOperationException("Close readiness target process identity changed.");
        uint pid;
        if (GetWindowThreadProcessId(window, out pid) == 0 || pid != (uint)process.Id)
            throw new InvalidOperationException("Close readiness HWND does not belong to the owned process.");
        uint flags = Scalar(window, 22);
        if ((flags & ~31u) != 0 || process.HasExited ||
            process.StartTime.ToUniversalTime().Ticks != expectedStartUtcTicks ||
            GetWindowThreadProcessId(window, out pid) == 0 || pid != (uint)process.Id)
            throw new InvalidOperationException("Close readiness flags or process identity changed.");
        return flags;
    }

    // Selector 34 reads the UI owner's native ListView/model synchronization
    // state. A failed update is never a completed, actionable Apply endpoint.
    public static uint ReadPreviewSynchronizationBound(
        System.Diagnostics.Process process, IntPtr window, long expectedStartUtcTicks) {
        if (process == null || window == IntPtr.Zero || process.HasExited ||
            process.StartTime.ToUniversalTime().Ticks != expectedStartUtcTicks)
            throw new InvalidOperationException("Preview synchronization target process identity changed.");
        uint pid;
        if (GetWindowThreadProcessId(window, out pid) == 0 || pid != (uint)process.Id)
            throw new InvalidOperationException("Preview synchronization HWND does not belong to the owned process.");
        uint synchronized = Scalar(window, 34);
        if (synchronized > 1 || process.HasExited ||
            process.StartTime.ToUniversalTime().Ticks != expectedStartUtcTicks ||
            GetWindowThreadProcessId(window, out pid) == 0 || pid != (uint)process.Id)
            throw new InvalidOperationException("Preview synchronization or process identity changed.");
        return synchronized;
    }

    // Additive selectors 23..33 expose QPC event clocks only for this diagnostic.
    // A matching revision around all split scalars proves one owner-thread frame.
    public static DarkReNamerGuiApplyClockFrame ReadGuiApplyClockBound(
        System.Diagnostics.Process process, IntPtr window, long expectedStartUtcTicks) {
        if (process == null || window == IntPtr.Zero || process.HasExited ||
            process.StartTime.ToUniversalTime().Ticks != expectedStartUtcTicks)
            throw new InvalidOperationException("GUI Apply clock target process identity changed.");
        uint pid;
        if (GetWindowThreadProcessId(window, out pid) == 0 || pid != (uint)process.Id)
            throw new InvalidOperationException("GUI Apply clock HWND does not belong to the owned process.");
        for (int attempt = 0; attempt < 4; attempt++) {
            ulong before = Pair(window, 31);
            DarkReNamerGuiApplyClockFrame frame = new DarkReNamerGuiApplyClockFrame {
                Frequency = Pair(window, 23),
                InitialApplyAcceptedTicks = Pair(window, 25),
                ConfirmationAcceptedTicks = Pair(window, 27),
                CancelAcceptedTicks = Pair(window, 29),
                CancelKind = Scalar(window, 33),
            };
            ulong after = Pair(window, 31);
            if (before != after) continue;
            if (frame.Frequency != (ulong)System.Diagnostics.Stopwatch.Frequency ||
                frame.Frequency == 0 || frame.CancelKind != 0 && frame.CancelKind != 4 ||
                (frame.CancelAcceptedTicks == 0) != (frame.CancelKind == 0))
                throw new InvalidOperationException("GUI Apply owner clock frequency or event kind differs.");
            if (process.HasExited ||
                process.StartTime.ToUniversalTime().Ticks != expectedStartUtcTicks ||
                GetWindowThreadProcessId(window, out pid) == 0 || pid != (uint)process.Id)
                throw new InvalidOperationException("GUI Apply clock target changed during query.");
            frame.Revision = after;
            return frame;
        }
        throw new InvalidOperationException("GUI Apply owner clock frame changed during query.");
    }

    // Selectors 35..36 latch the first Paths import's committed native Cancel
    // control availability. This is an owner-thread state change, not a pixel
    // presentation or the possibly coalesced status text.
    public static DarkReNamerGuiImportFeedbackClockFrame ReadImportFeedbackClockBound(
        System.Diagnostics.Process process, IntPtr window, long expectedStartUtcTicks) {
        if (process == null || window == IntPtr.Zero || process.HasExited ||
            process.StartTime.ToUniversalTime().Ticks != expectedStartUtcTicks)
            throw new InvalidOperationException("Import feedback target process identity changed.");
        uint pid;
        if (GetWindowThreadProcessId(window, out pid) == 0 || pid != (uint)process.Id)
            throw new InvalidOperationException("Import feedback HWND does not belong to the owned process.");
        for (int attempt = 0; attempt < 4; attempt++) {
            ulong before = Pair(window, 31);
            DarkReNamerGuiImportFeedbackClockFrame frame = new DarkReNamerGuiImportFeedbackClockFrame {
                Frequency = Pair(window, 23),
                ImportFeedbackTicks = Pair(window, 35),
            };
            ulong after = Pair(window, 31);
            if (before != after) continue;
            if (frame.Frequency != (ulong)System.Diagnostics.Stopwatch.Frequency ||
                frame.Frequency == 0 || process.HasExited ||
                process.StartTime.ToUniversalTime().Ticks != expectedStartUtcTicks ||
                GetWindowThreadProcessId(window, out pid) == 0 || pid != (uint)process.Id)
                throw new InvalidOperationException("Import feedback clock or target changed during query.");
            frame.Revision = after;
            return frame;
        }
        throw new InvalidOperationException("Import feedback clock frame changed during query.");
    }

    public static DarkReNamerIconStatusSnapshot ReadBound(
        System.Diagnostics.Process process, IntPtr window, long expectedStartUtcTicks) {
        if (process == null || window == IntPtr.Zero || process.HasExited ||
            process.StartTime.ToUniversalTime().Ticks != expectedStartUtcTicks)
            throw new InvalidOperationException("Icon status target process identity changed.");
        uint pid;
        if (GetWindowThreadProcessId(window, out pid) == 0 || pid != (uint)process.Id)
            throw new InvalidOperationException("Icon status HWND does not belong to the owned process.");
        for (int attempt = 0; attempt < 4; attempt++) {
            try {
                ulong before = Pair(window, 15);
                if ((before & 1) != 0) continue;
                if (Scalar(window, 0) != 1)
                    throw new InvalidOperationException("Unsupported icon status query version.");
                ulong modelBefore = Pair(window, 19);
                DarkReNamerIconStatusSnapshot value = new DarkReNamerIconStatusSnapshot {
                    Session = Pair(window, 1), Generation = Pair(window, 3),
                    Bootstrap = Scalar(window, 5), Queued = Scalar(window, 6),
                    InFlight = Scalar(window, 7), Undrained = Scalar(window, 8),
                    UnresolvedRows = Scalar(window, 9), Cursor = Scalar(window, 10),
                    Settled = Scalar(window, 11), WorkerJoined = Scalar(window, 12),
                    ReconcileRows = Scalar(window, 13), BatchAck = Scalar(window, 14),
                    DemandExhausted = Scalar(window, 17), DemandRemaining = Scalar(window, 18),
                    UnavailableOrRetiring = Scalar(window, 21),
                };
                ulong modelAfter = Pair(window, 19);
                ulong after = Pair(window, 15);
                if (before != after || (after & 1) != 0 || modelBefore != modelAfter) continue;
                if (value.Bootstrap > 2 || value.Settled > 1 || value.WorkerJoined > 1 ||
                    value.DemandExhausted > 1 || value.UnavailableOrRetiring > 1)
                    throw new InvalidOperationException("Icon status scalar flags are invalid.");
                if (process.HasExited || process.StartTime.ToUniversalTime().Ticks != expectedStartUtcTicks ||
                    GetWindowThreadProcessId(window, out pid) == 0 || pid != (uint)process.Id)
                    throw new InvalidOperationException("Icon status target changed during query.");
                value.ModelRevision = modelAfter;
                value.StatusRevision = after;
                return value;
            }
            catch (InvalidOperationException error) {
                if (error.Message != "Icon status query is unpublished or unstable.") throw;
            }
        }
        throw new InvalidOperationException("Icon status query did not produce a stable published snapshot.");
    }
}
'@
}
