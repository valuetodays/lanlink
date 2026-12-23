// Isolated native Windows IPC probe. No production API or new dependency.
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Security.Principal;

public static class LanLinkPipeProbe {
    [StructLayout(LayoutKind.Sequential)]
    private struct SecurityAttributes {
        public int Length;
        public IntPtr Descriptor;
        public int InheritHandle;
    }
    [StructLayout(LayoutKind.Sequential)]
    private struct SidAndAttributes {
        public IntPtr Sid;
        public uint Attributes;
    }
    [DllImport("advapi32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    private static extern bool ConvertStringSecurityDescriptorToSecurityDescriptor(
        string sddl, uint revision, out IntPtr sd, IntPtr size);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    private static extern IntPtr CreateNamedPipe(
        string name, uint openMode, uint pipeMode, uint maxInstances,
        uint outputSize, uint inputSize, uint defaultTimeout, ref SecurityAttributes attributes);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    private static extern IntPtr CreateFile(
        string name, uint access, uint share, IntPtr security, uint creation,
        uint flags, IntPtr template);
    [DllImport("kernel32.dll", SetLastError=true)]
    private static extern bool ConnectNamedPipe(IntPtr pipe, IntPtr overlapped);
    [DllImport("kernel32.dll", SetLastError=true)]
    private static extern bool ReadFile(IntPtr handle, byte[] bytes, uint count, out uint read, IntPtr overlapped);
    [DllImport("kernel32.dll", SetLastError=true)]
    private static extern bool WriteFile(IntPtr handle, byte[] bytes, uint count, out uint written, IntPtr overlapped);
    [DllImport("kernel32.dll", SetLastError=true)]
    private static extern bool CloseHandle(IntPtr handle);
    [DllImport("kernel32.dll")]
    private static extern IntPtr LocalFree(IntPtr memory);
    [DllImport("advapi32.dll")]
    private static extern uint GetSecurityInfo(IntPtr handle, int objectType, uint info, out IntPtr owner, IntPtr group, IntPtr dacl, IntPtr sacl, out IntPtr descriptor);
    [DllImport("advapi32.dll", SetLastError=true)]
    private static extern bool CreateRestrictedToken(
        IntPtr token, uint flags, uint disableCount, IntPtr disabled,
        uint deleteCount, IntPtr deleted, uint restrictCount,
        [In] SidAndAttributes[] restricted, out IntPtr result);

    [DllImport("advapi32.dll", EntryPoint="LogonUserW", CharSet=CharSet.Unicode, SetLastError=true)]
    private static extern bool LogonUser(
        string user, string domain, IntPtr password, int logonType, int provider, out IntPtr token);

    // P01.05B: use a real different local account, not just a restricted owner token.
    // Called only by the disposable CI runner fixture; never change the pipe DACL.
    public static void CheckOtherLocalUser(string user, string expectedSid, System.Security.SecureString password) {
        using (WindowsIdentity owner = WindowsIdentity.GetCurrent()) {
            string name = @"\\.\pipe\lanlink-v1-" + owner.User.Value;
            Require(expectedSid != owner.User.Value, "fixture must have a different SID");
            IntPtr valid = ProductionClient(name, owner.User.Value);
            Require(CloseHandle(valid), "owner connection close failed");
            IntPtr token = IntPtr.Zero;
            IntPtr secret = Marshal.SecureStringToGlobalAllocUnicode(password);
            try {
                // LOGON32_LOGON_INTERACTIVE, LOGON32_PROVIDER_DEFAULT.
                if (!LogonUser(user, Environment.MachineName, secret, 2, 0, out token)) {
                    throw new Win32Exception(Marshal.GetLastWin32Error());
                }
            } finally {
                Marshal.ZeroFreeGlobalAllocUnicode(secret);
            }
            try {
                using (WindowsImpersonationContext context = WindowsIdentity.Impersonate(token))
                using (WindowsIdentity clientIdentity = WindowsIdentity.GetCurrent()) {
                    Require(clientIdentity.User.Value == expectedSid, "wrong fixture identity");
                    var principal = new WindowsPrincipal(clientIdentity);
                    Require(!principal.IsInRole(WindowsBuiltInRole.Administrator), "fixture is administrator");
                    Require(principal.IsInRole(new SecurityIdentifier("S-1-5-4")), "not interactive logon");
                    Require(!principal.IsInRole(new SecurityIdentifier("S-1-5-2")), "network logon not accepted as evidence");
                    IntPtr client = Open(name);
                    int error = Marshal.GetLastWin32Error();
                    if (client != Invalid) {
                        CloseHandle(client);
                        throw new InvalidOperationException("other local user connected");
                    }
                    Require(error == 5, "expected ACCESS_DENIED, actual=" + error);
                }
                Console.WriteLine("[PASS] independent non-admin interactive SID denied by production pipe DACL");
            } finally {
                CloseHandle(token);
            }
            Request(name, owner.User.Value, "status", "\"ok\":true,\"result\":{\"state\":\"running\"}");
        }
    }

    private static readonly IntPtr Invalid = new IntPtr(-1);
    private static void Require(bool condition, string message) {
        if (!condition) {
            throw new InvalidOperationException(message);
        }
    }
    private static IntPtr Open(string name) {
        // FILE_READ_DATA | FILE_WRITE_DATA | READ_CONTROL | SYNCHRONIZE (not FILE_CREATE_PIPE_INSTANCE).
        // SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION prevents client impersonation.
        return CreateFile(name, 0x00120003, 0, IntPtr.Zero, 3, 0x00110000, IntPtr.Zero);
    }
    private static void CheckRestrictedClient(string name, WindowsIdentity identity) {
        var restrictedSid = new SecurityIdentifier("S-1-5-12");
        byte[] data = new byte[restrictedSid.BinaryLength];
        restrictedSid.GetBinaryForm(data, 0);
        IntPtr sid = Marshal.AllocHGlobal(data.Length);
        IntPtr token = IntPtr.Zero;
        try {
            Marshal.Copy(data, 0, sid, data.Length);
            var list = new SidAndAttributes[] { new SidAndAttributes { Sid = sid, Attributes = 0 } };
            if (!CreateRestrictedToken(identity.Token, 1, 0, IntPtr.Zero, 0, IntPtr.Zero, 1, list, out token)) {
                throw new Win32Exception(Marshal.GetLastWin32Error());
            }
            using (WindowsImpersonationContext context = WindowsIdentity.Impersonate(token)) {
                IntPtr client = Open(name);
                int error = Marshal.GetLastWin32Error();
                if (client != Invalid) {
                    CloseHandle(client);
                    throw new InvalidOperationException("restricted token unexpectedly connected");
                }
                Require(error == 5, "expected ACCESS_DENIED, actual=" + error);
            }
            Console.WriteLine("[PASS] restricted token denied by native DACL");
        } finally {
            if (token != IntPtr.Zero) {
                CloseHandle(token);
            }
            Marshal.FreeHGlobal(sid);
        }
    }
    private static void Send(IntPtr handle, byte[] data) {
        uint written;
        if (!WriteFile(handle, data, (uint)data.Length, out written, IntPtr.Zero)) {
            throw new Win32Exception(Marshal.GetLastWin32Error());
        }
        Require(written == data.Length, "short write");
    }
    private static void Receive(IntPtr handle, byte[] expected) {
        int offset = 0;
        while (offset < expected.Length) {
            byte[] chunk = new byte[expected.Length - offset];
            uint read;
            if (!ReadFile(handle, chunk, (uint)chunk.Length, out read, IntPtr.Zero)) {
                throw new Win32Exception(Marshal.GetLastWin32Error());
            }
            Require(read > 0, "unexpected EOF");
            for (int i = 0; i < read; i++) {
                Require(chunk[i] == expected[offset+i], "unexpected data");
            }
            offset += (int)read;
        }
    }
    public static void Run() {
        string name = @"\\.\pipe\lanlink-p01-probe-" + Guid.NewGuid().ToString("N");
        using (WindowsIdentity identity = WindowsIdentity.GetCurrent()) {
            // Protected exact-user allow and NETWORK deny. No SID is written to logs.
            string sddl = "O:" + identity.User.Value + "D:P(D;;GA;;;NU)(A;;GA;;;" + identity.User.Value + ")";
            IntPtr descriptor;
            if (!ConvertStringSecurityDescriptorToSecurityDescriptor(sddl, 1, out descriptor, IntPtr.Zero)) {
                throw new Win32Exception(Marshal.GetLastWin32Error());
            }
            IntPtr server = Invalid;
            IntPtr client = Invalid;
            try {
                var attributes = new SecurityAttributes {
                    Length = Marshal.SizeOf(typeof(SecurityAttributes)),
                    Descriptor = descriptor,
                    InheritHandle = 0
                };
                // PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE;
                // byte mode, blocking, PIPE_REJECT_REMOTE_CLIENTS.
                server = CreateNamedPipe(name, 0x00080003, 8, 2, 4096, 4096, 1000, ref attributes);
                if (server == Invalid) {
                    throw new Win32Exception(Marshal.GetLastWin32Error());
                }
                // Allow a second instance in principle: prove FIRST_PIPE_INSTANCE, not capacity exhaustion.
                IntPtr duplicate = CreateNamedPipe(name, 0x00080003, 8, 2, 4096, 4096, 1000, ref attributes);
                int collision = Marshal.GetLastWin32Error();
                if (duplicate != Invalid) {
                    CloseHandle(duplicate);
                    throw new InvalidOperationException("duplicate first pipe created");
                }
                Require(collision == 5, "expected duplicate ACCESS_DENIED, actual=" + collision);
                Console.WriteLine("[PASS] exclusive first pipe");
                CheckRestrictedClient(name, identity);
                client = Open(name);
                if (client == Invalid) {
                    throw new Win32Exception(Marshal.GetLastWin32Error());
                }
                IntPtr owner;
                IntPtr ownerDescriptor;
                uint ownerError = GetSecurityInfo(client, 1, 1, out owner, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, out ownerDescriptor);
                Require(ownerError == 0, "GetSecurityInfo failed: " + ownerError);
                try {
                    Require(new SecurityIdentifier(owner).Equals(identity.User), "unexpected pipe owner");
                    Console.WriteLine("[PASS] connected pipe owner matches current SID");
                } finally {
                    LocalFree(ownerDescriptor);
                }
                if (!ConnectNamedPipe(server, IntPtr.Zero)) {
                    int error = Marshal.GetLastWin32Error();
                    Require(error == 535, "ConnectNamedPipe failed: " + error); // ERROR_PIPE_CONNECTED
                }
                byte[] ping = {0, 0, 0, 4, 112, 105, 110, 103};
                byte[] pong = {0, 0, 0, 4, 112, 111, 110, 103};
                Send(client, ping);
                Receive(server, ping);
                Send(server, pong);
                Receive(client, pong);
                Console.WriteLine("[PASS] native named pipe round trip");
            } finally {
                if (client != Invalid) {
                    CloseHandle(client);
                }
                if (server != Invalid) {
                    CloseHandle(server);
                }
                LocalFree(descriptor);
            }
        }
    }

    private static IntPtr ProductionClient(string name, string sid) {
        IntPtr client = Invalid;
        var deadline = System.Diagnostics.Stopwatch.StartNew();
        while (deadline.ElapsedMilliseconds < 3000) {
            client = Open(name);
            if (client != Invalid) {
                break;
            }
            int error = Marshal.GetLastWin32Error();
            Require(error == 231, "expected busy while reconnecting, actual=" + error);
            System.Threading.Thread.Sleep(20);
        }
        Require(client != Invalid, "production pipe connect timed out");
        try {
            IntPtr owner, descriptor;
            uint result = GetSecurityInfo(client, 1, 1, out owner, IntPtr.Zero,
                IntPtr.Zero, IntPtr.Zero, out descriptor);
            Require(result == 0, "production owner query failed");
            try {
                Require(new SecurityIdentifier(owner).Value == sid, "wrong production owner");
            } finally {
                LocalFree(descriptor);
            }
            return client;
        } catch {
            CloseHandle(client);
            throw;
        }
    }

    private static byte[] Frame(string json) {
        byte[] payload = System.Text.Encoding.UTF8.GetBytes(json);
        byte[] frame = new byte[payload.Length + 4];
        frame[0] = (byte)(payload.Length >> 24);
        frame[1] = (byte)(payload.Length >> 16);
        frame[2] = (byte)(payload.Length >> 8);
        frame[3] = (byte)payload.Length;
        Array.Copy(payload, 0, frame, 4, payload.Length);
        return frame;
    }

    private static void Request(string name, string sid, string method, string result) {
        IntPtr client = ProductionClient(name, sid);
        try {
            Send(client, Frame("{\"v\":1,\"kind\":\"request\",\"request_id\":\"r-1\",\"method\":\"" + method + "\",\"params\":{}}"));
            Receive(client, Frame("{\"v\":1,\"kind\":\"response\",\"request_id\":\"r-1\"," + result + "}"));
        } finally {
            CloseHandle(client);
        }
        Console.WriteLine("[PASS] actual daemon " + method);
    }

    private static void RejectedFrame(string name, string sid, byte[] bytes, bool stalled) {
        IntPtr client = ProductionClient(name, sid);
        try {
            var timer = System.Diagnostics.Stopwatch.StartNew();
            Send(client, bytes);
            byte[] buffer = new byte[1];
            uint read;
            bool result = ReadFile(client, buffer, 1, out read, IntPtr.Zero);
            int error = Marshal.GetLastWin32Error();
            Require((result && read == 0) ||
                    (!result && (error == 109 || error == 232 || error == 233)),
                    "unexpected malformed frame response");
            if (stalled) {
                Require(timer.ElapsedMilliseconds >= 4000 && timer.ElapsedMilliseconds <= 7000,
                    "stalled frame deadline exceeded");
            }
        } finally {
            CloseHandle(client);
        }
    }

    // Only called by the disposable CI process test.
    public static void CheckProductionEndpoint() {
        using (WindowsIdentity identity = WindowsIdentity.GetCurrent()) {
            string sid = identity.User.Value;
            string name = @"\\.\pipe\lanlink-v1-" + sid;
            CheckRestrictedClient(name, identity);
            Request(name, sid, "status", "\"ok\":true,\"result\":{\"state\":\"running\"}");
            RejectedFrame(name, sid, new byte[] {0, 1, 0, 1}, false);
            RejectedFrame(name, sid, new byte[] {0}, true);
            Console.WriteLine("[PASS] oversized and stalled frames rejected");
            Request(name, sid, "st\\u0061tus", "\"ok\":true,\"result\":{\"state\":\"running\"}");
            string valid = "{\"v\":1,\"kind\":\"request\",\"request_id\":\"r-1\",\"method\":\"status\",\"params\":{}}";
            RejectedFrame(name, sid, Frame(valid.Replace("\"v\":1", "\"v\":1,\"\\u0076\":1")), false);
            RejectedFrame(name, sid, Frame(valid.Replace("\"v\":1", "\"v\":2")), false);
            RejectedFrame(name, sid, Frame(valid.Replace("\"params\":{}", "\"params\":[]")), false);
            Console.WriteLine("[PASS] JSON escapes, duplicate fields, version and object shape");
            Request(name, sid, "unknown", "\"ok\":false,\"error\":{\"code\":\"UNKNOWN_METHOD\"}");
            Request(name, sid, "status", "\"ok\":true,\"result\":{\"state\":\"running\"}");
        }
    }

    public static void CheckProductionStop() {
        using (WindowsIdentity identity = WindowsIdentity.GetCurrent()) {
            string sid = identity.User.Value;
            string name = @"\\.\pipe\lanlink-v1-" + sid;
            Request(name, sid, "stop", "\"ok\":true,\"result\":{\"state\":\"stopping\"}");
        }
    }
}
