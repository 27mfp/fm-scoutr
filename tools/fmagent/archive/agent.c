/*
 * fmagent v6 — the in-process bridge.
 *
 * Loaded through the version.dll slot (see version.def). It never patches game code and never calls
 * the IL2CPP runtime from its own thread: the runtime is only touched from the game's UI thread,
 * through a WH_CALLWNDPROC hook, which is where every message-pumping frame runs. Requests arrive
 * over TCP on loopback and are executed there, one at a time.
 *
 * Ops: ping, dump_ui, list_objects, call.
 */

#define WIN32_LEAN_AND_MEAN
#include <winsock2.h>
#include <windows.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#define PORT 27127
#define MAX_REPLY (2 * 1024 * 1024)
#define MAX_DEPTH 12
#define MAX_NODES 2000

/* ---- IL2CPP runtime ------------------------------------------------------ */

typedef void *(*fn_domain_get)(void);
typedef void *(*fn_thread_attach)(void *);
typedef void *(*fn_class_from_name)(void *image, const char *ns, const char *name);
typedef void **(*fn_domain_get_assemblies)(void *, size_t *);
typedef void *(*fn_assembly_get_image)(void *);
typedef const char *(*fn_class_get_name)(void *);
typedef const char *(*fn_class_get_namespace)(void *);
typedef void *(*fn_class_get_method_from_name)(void *, const char *, int);
typedef void *(*fn_runtime_invoke)(void *, void *, void **, void **);
typedef void *(*fn_class_get_type)(void *);
typedef void *(*fn_type_get_object)(void *);
typedef unsigned int (*fn_array_length)(void *);
typedef void *(*fn_object_get_class)(void *);

static struct {
    fn_domain_get domain_get;
    fn_thread_attach thread_attach;
    fn_class_from_name class_from_name;
    fn_domain_get_assemblies domain_get_assemblies;
    fn_assembly_get_image assembly_get_image;
    fn_class_get_name class_get_name;
    fn_class_get_namespace class_get_namespace;
    fn_class_get_method_from_name class_get_method_from_name;
    fn_runtime_invoke runtime_invoke;
    fn_class_get_type class_get_type;
    fn_type_get_object type_get_object;
    fn_array_length array_length;
    fn_object_get_class object_get_class;
} rt;

static int resolve(void *gameassembly) {
    struct { const char *name; void **slot; } symbols[] = {
        {"il2cpp_domain_get", (void **)&rt.domain_get},
        {"il2cpp_thread_attach", (void **)&rt.thread_attach},
        {"il2cpp_class_from_name", (void **)&rt.class_from_name},
        {"il2cpp_domain_get_assemblies", (void **)&rt.domain_get_assemblies},
        {"il2cpp_assembly_get_image", (void **)&rt.assembly_get_image},
        {"il2cpp_class_get_name", (void **)&rt.class_get_name},
        {"il2cpp_class_get_namespace", (void **)&rt.class_get_namespace},
        {"il2cpp_class_get_method_from_name", (void **)&rt.class_get_method_from_name},
        {"il2cpp_runtime_invoke", (void **)&rt.runtime_invoke},
        {"il2cpp_class_get_type", (void **)&rt.class_get_type},
        {"il2cpp_type_get_object", (void **)&rt.type_get_object},
        {"il2cpp_array_length", (void **)&rt.array_length},
        {"il2cpp_object_get_class", (void **)&rt.object_get_class},
    };
    for (size_t i = 0; i < sizeof symbols / sizeof symbols[0]; i++) {
        *symbols[i].slot = (void *)GetProcAddress(gameassembly, symbols[i].name);
        if (!*symbols[i].slot) return 0;
    }
    return 1;
}

/* ---- a minimal growable JSON writer -------------------------------------- */

typedef struct { char *data; size_t len, cap; } buf;

static void bput(buf *b, const char *text) {
    size_t n = strlen(text);
    if (b->len + n + 1 >= b->cap) n = b->cap - b->len - 1;
    memcpy(b->data + b->len, text, n);
    b->len += n;
    b->data[b->len] = 0;
}

static void bprintf(buf *b, const char *fmt, ...) {
    char tmp[512];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(tmp, sizeof tmp, fmt, ap);
    va_end(ap);
    bput(b, tmp);
}

static void bjson(buf *b, const char *text) {
    if (!text) { bput(b, "null"); return; }
    char out[512];
    size_t j = 0;
    out[j++] = '"';
    for (const unsigned char *p = (const unsigned char *)text; *p && j < sizeof out - 8; p++) {
        if (*p == '"' || *p == '\\') { out[j++] = '\\'; out[j++] = (char)*p; }
        else if (*p == '\n') { out[j++] = '\\'; out[j++] = 'n'; }
        else if (*p == '\r') { out[j++] = '\\'; out[j++] = 'r'; }
        else if (*p == '\t') { out[j++] = '\\'; out[j++] = 't'; }
        else if (*p < 0x20) { j += (size_t)snprintf(out + j, sizeof out - j, "\\u%04x", *p); }
        else out[j++] = (char)*p;
    }
    out[j++] = '"';
    out[j] = 0;
    bput(b, out);
}

/* ---- managed helpers ----------------------------------------------------- */

/* Resolve a class by trying every image: the namespace alone does not say which assembly. */
static void *find_class(const char *ns, const char *name) {
    size_t count = 0;
    void **assemblies = rt.domain_get_assemblies(rt.domain_get(), &count);
    if (!assemblies) return NULL;
    for (size_t i = 0; i < count; i++) {
        void *image = rt.assembly_get_image(assemblies[i]);
        if (!image) continue;
        void *klass = rt.class_from_name(image, ns, name);
        if (klass) return klass;
    }
    return NULL;
}

static void *invoke(void *method, void *instance, void **args, void **exception) {
    if (!method) return NULL;
    *exception = NULL;
    return rt.runtime_invoke(method, instance, args, exception);
}

static void *call0(void *klass, void *instance, const char *method) {
    void *exception = NULL;
    void *value = invoke(rt.class_get_method_from_name(klass, method, 0), instance, NULL, &exception);
    return exception ? NULL : value;
}

static const char *string_of(void *managed_string) {
    if (!managed_string) return NULL;
    /* Il2CppString: Il2CppObject header (16), int32 length (4), UTF-16 chars at offset 20. */
    int32_t length = *(int32_t *)((char *)managed_string + 16);
    if (length <= 0 || length > 4000) return NULL;
    static char out[8192];
    const uint16_t *chars = (const uint16_t *)((char *)managed_string + 20);
    int j = 0;
    for (int i = 0; i < length && j < (int)sizeof out - 4; i++) {
        uint32_t c = chars[i];
        if (c < 0x80) out[j++] = (char)c;
        else if (c < 0x800) { out[j++] = (char)(0xC0 | (c >> 6)); out[j++] = (char)(0x80 | (c & 0x3F)); }
        else { out[j++] = (char)(0xE0 | (c >> 12)); out[j++] = (char)(0x80 | ((c >> 6) & 0x3F));
               out[j++] = (char)(0x80 | (c & 0x3F)); }
    }
    out[j] = 0;
    return out;
}

/* ---- dump_ui ------------------------------------------------------------- */

static void walk(void *node, int depth, buf *out, int *nodes) {
    if (!node || depth > MAX_DEPTH || *nodes >= MAX_NODES) return;
    (*nodes)++;

    void *klass = rt.object_get_class(node);
    const char *type = klass ? rt.class_get_name(klass) : "?";
    const char *name = string_of(call0(klass, node, "get_name"));
    const char *text = string_of(call0(klass, node, "get_text"));
    int enabled = call0(klass, node, "get_enabledSelf") != NULL;

    if (*nodes > 1) bput(out, ",");
    bput(out, "{\"type\":");
    bjson(out, type);
    bput(out, ",\"name\":");
    bjson(out, name);
    if (text && *text) { bput(out, ",\"text\":"); bjson(out, text); }
    bprintf(out, ",\"enabled\":%s,\"children\":[", enabled ? "true" : "false");

    void *child_count = call0(klass, node, "get_childCount");
    int count = child_count ? *(int32_t *)((char *)child_count + 16) : 0;
    void *element_at = rt.class_get_method_from_name(klass, "ElementAt", 1);
    for (int i = 0; i < count && *nodes < MAX_NODES; i++) {
        int32_t index = i;
        void *args[1] = {&index};
        void *exception = NULL;
        void *child = invoke(element_at, node, args, &exception);
        if (exception || !child) continue;
        walk(child, depth + 1, out, nodes);
    }
    bput(out, "]}");
}

static void op_dump_ui(buf *out) {
    void *object_klass = find_class("UnityEngine", "Object");
    void *document_klass = find_class("UnityEngine.UIElements", "UIDocument");
    if (!object_klass || !document_klass) {
        bput(out, "{\"error\":\"UIElements is not loaded\"}");
        return;
    }
    void *type = rt.type_get_object(rt.class_get_type(document_klass));
    void *args[1] = {type};
    void *exception = NULL;
    void *array = invoke(rt.class_get_method_from_name(object_klass, "FindObjectsOfType", 1),
                         NULL, args, &exception);
    if (exception || !array) {
        bput(out, "{\"error\":\"FindObjectsOfType(UIDocument) failed, are we on the main thread?\"}");
        return;
    }
    unsigned int length = rt.array_length(array);
    int nodes = 0;
    bput(out, "{\"documents\":[");
    for (unsigned int i = 0; i < length; i++) {
        void *document = *(void **)((char *)array + 32 + (size_t)i * 8);
        if (!document) continue;
        void *root = call0(document_klass, document, "get_rootVisualElement");
        if (!root) continue;
        bprintf(out, "%s{\"index\":%u,\"root\":", i == 0 ? "" : ",", i);
        walk(root, 0, out, &nodes);
        bput(out, "}");
    }
    bprintf(out, "],\"nodes\":%d}", nodes);
}

/* ---- the request pump ---------------------------------------------------- */

static void logf(const char *fmt, ...) {
    FILE *file = fopen("Z:\\tmp\\fmagent.log", "a");
    if (!file) return;
    va_list ap;
    va_start(ap, fmt);
    vfprintf(file, fmt, ap);
    va_end(ap);
    fputc('\n', file);
    fclose(file);
}

static HHOOK g_hook;
static DWORD g_hooked_thread;
static DWORD g_hook_error;
static volatile LONG g_fires;
static DWORD ui_thread_id(void);

static CRITICAL_SECTION lock;
static HANDLE go, done;
static volatile LONG pending;
static char request[4096];
static char reply[MAX_REPLY];

/* send() may accept only part of the buffer, especially for a large reply; loop until done. */
static void send_all(SOCKET client, const char *data, size_t len) {
    size_t sent = 0;
    while (sent < len) {
        int chunk = send(client, data + sent, (int)(len - sent), 0);
        if (chunk <= 0) return;
        sent += (size_t)chunk;
    }
}

static void op_ping(buf *out) {
    bprintf(out, "{\"agent\":\"fmagent-6\",\"pid\":%lu,\"on_ui_thread\":%lu,"
                 "\"hooked_thread\":%lu,\"hooked\":%s,\"hook_error\":%lu,\"hook_fires\":%ld}",
            GetCurrentProcessId(), GetCurrentThreadId(), g_hooked_thread,
            g_hook ? "true" : "false", g_hook_error, (long)g_fires);
}

/* Answer on the socket thread: diagnostics must not depend on the mechanism they diagnose. */
static int is_ping(const char *line) {
    return strstr(line, "\"op\"") && strstr(line, "ping") != NULL;
}

static void op_list_objects(const char *type, buf *out) {
    char ns[128] = {0}, name[128] = {0};
    const char *dot = strrchr(type, '.');
    if (dot) {
        size_t n = (size_t)(dot - type);
        if (n >= sizeof ns) n = sizeof ns - 1;
        memcpy(ns, type, n);
        snprintf(name, sizeof name, "%s", dot + 1);
    } else {
        snprintf(name, sizeof name, "%s", type);
    }
    void *klass = find_class(ns, name);
    if (!klass) { bprintf(out, "{\"error\":\"class %s not found\"}", type); return; }
    bprintf(out, "{\"class\":\"%s\",\"namespace\":\"%s\"}", name, ns);
}

/* Execute one queued request. Runs on the game's UI thread. */
static void execute(const char *line) {
    buf out = {reply, 0, sizeof reply};
    reply[0] = 0;

    long id = 0;
    const char *id_at = strstr(line, "\"id\"");
    if (id_at) id = strtol(id_at + 4 + strcspn(id_at + 4, "-0123456789"), NULL, 10);

    const char *op_at = strstr(line, "\"op\"");
    char op[64] = {0};
    if (op_at) {
        const char *q = strchr(op_at + 4, '"');
        const char *end = q ? strchr(q + 1, '"') : NULL;
        if (q && end && (size_t)(end - q - 1) < sizeof op)
            memcpy(op, q + 1, (size_t)(end - q - 1));
    }

    logf("execute start op=%s", op);
    bprintf(&out, "{\"id\":%ld,\"ok\":true,\"result\":", id);
    if (strcmp(op, "whoami") == 0) {
        bprintf(&out, "{\"pid\":%lu,\"thread\":%lu}", GetCurrentProcessId(), GetCurrentThreadId());
    } else if (strcmp(op, "ping") == 0) op_ping(&out);
    else if (strcmp(op, "dump_ui") == 0) op_dump_ui(&out);
    else if (strcmp(op, "list_objects") == 0) {
        const char *t = strstr(line, "\"type\"");
        char type[160] = {0};
        if (t) {
            const char *q = strchr(t + 6, '"');
            const char *end = q ? strchr(q + 1, '"') : NULL;
            if (q && end && (size_t)(end - q - 1) < sizeof type)
                memcpy(type, q + 1, (size_t)(end - q - 1));
        }
        op_list_objects(type, &out);
    } else {
        bput(&out, "{\"error\":\"unknown op\"}");
    }
    bput(&out, "}");
}

/* WH_GETMESSAGE fires for every message the thread retrieves, which Unity does every frame;
 * WH_CALLWNDPROC only fires for messages another thread *sends*, and a game with its own input
 * loop may send almost none. */
static LRESULT CALLBACK message_hook(int code, WPARAM wparam, LPARAM lparam) {
    (void)wparam;
    (void)lparam;
    InterlockedIncrement(&g_fires);
    if (code >= 0 && InterlockedCompareExchange(&pending, 0, 0)) {
        EnterCriticalSection(&lock);
        if (pending) {
            /* Clear the flag *before* running: the work below pumps the message queue, which
             * re-enters this hook, and a flag still set would run the same request again. */
            pending = 0;
            DWORD started = GetTickCount();
            execute(request);
            logf("executed in %lu ms", GetTickCount() - started);
            SetEvent(done);
        }
        LeaveCriticalSection(&lock);
    }
    return CallNextHookEx(NULL, code, wparam, lparam);
}

/* The thread that owns a window of this process: the one that pumps messages. */
/* The window that matters appears a few seconds after the process starts, and it may belong to a
 * different thread than the first visible one. Keep watching and move the hook when it does. */
static DWORD WINAPI supervisor(void *unused) {
    (void)unused;
    for (int i = 0; i < 3600; i++) {
        DWORD thread = ui_thread_id();
        if (thread && thread != g_hooked_thread) {
            if (g_hook) UnhookWindowsHookEx(g_hook);
            g_hook = SetWindowsHookExA(WH_GETMESSAGE, message_hook, NULL, thread);
            g_hooked_thread = g_hook ? thread : 0;
            if (!g_hook) g_hook_error = GetLastError();
            logf("hook thread %lu -> %s err %lu", thread, g_hook ? "ok" : "failed", g_hook_error);
        }
        Sleep(500);
    }
    return 0;
}

static DWORD ui_thread_id(void) {
    DWORD pid = GetCurrentProcessId();
    HWND found = NULL;
    for (HWND window = GetTopWindow(NULL); window; window = GetWindow(window, GW_HWNDNEXT)) {
        DWORD owner = 0;
        GetWindowThreadProcessId(window, &owner);
        if (owner != pid || !IsWindowVisible(window)) continue;
        char title[128] = {0};
        GetWindowTextA(window, title, sizeof title);
        if (!found) found = window;
        if (strstr(title, "Football Manager")) { found = window; break; }
    }
    return found ? GetWindowThreadProcessId(found, NULL) : 0;
}

/* ---- the socket side ----------------------------------------------------- */

static DWORD WINAPI worker(void *unused) {
    (void)unused;
    InitializeCriticalSection(&lock);
    go = CreateEventA(NULL, FALSE, FALSE, NULL);
    done = CreateEventA(NULL, FALSE, FALSE, NULL);

    void *gameassembly = NULL;
    for (int i = 0; i < 600; i++) {
        gameassembly = GetModuleHandleA("GameAssembly.dll");
        if (gameassembly && resolve(gameassembly)) break;
        gameassembly = NULL;
        Sleep(200);
    }
    if (!gameassembly) return 0;

    CreateThread(NULL, 0, supervisor, NULL, 0, NULL);

    WSADATA wsa;
    WSAStartup(MAKEWORD(2, 2), &wsa);
    SOCKET server = socket(AF_INET, SOCK_STREAM, 0);
    struct sockaddr_in address;
    memset(&address, 0, sizeof address);
    address.sin_family = AF_INET;
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    address.sin_port = htons(PORT);
    if (server == INVALID_SOCKET || bind(server, (struct sockaddr *)&address, sizeof address) != 0) {
        logf("bind failed, pid %lu, err %d", GetCurrentProcessId(), WSAGetLastError());
        return 0;
    }
    logf("listening, pid %lu", GetCurrentProcessId());
    listen(server, 4);

    for (;;) {
        SOCKET client = accept(server, NULL, NULL);
        if (client == INVALID_SOCKET) continue;
        char line[4096];
        size_t used = 0;
        for (;;) {
            int got = recv(client, line + used, (int)sizeof line - (int)used - 1, 0);
            if (got <= 0) break;
            used += (size_t)got;
            line[used] = 0;
            char *newline;
            while ((newline = strchr(line, '\n')) != NULL) {
                *newline = 0;
                logf("request pid %lu: %s", GetCurrentProcessId(), line);
                if (is_ping(line)) {
                    /* static, not stack: these are megabytes and the socket thread has a 1 MB stack */
                    static char local[MAX_REPLY];
                    static char wrapped[MAX_REPLY];
                    buf out = {local, 0, sizeof local};
                    op_ping(&out);
                    snprintf(wrapped, sizeof wrapped, "{\"id\":0,\"ok\":true,\"result\":%s}", local);
                    send_all(client, wrapped, strlen(wrapped));
                    send_all(client, "\n", 1);
                    memmove(line, newline + 1, used - (size_t)(newline + 1 - line) + 1);
                    used = strlen(line);
                    continue;
                }
                EnterCriticalSection(&lock);
                snprintf(request, sizeof request, "%s", line);
                pending = 1;
                LeaveCriticalSection(&lock);
                if (WaitForSingleObject(done, 25000) == WAIT_OBJECT_0) {
                    send_all(client, reply, strlen(reply));
                } else {
                    const char *timeout =
                        "{\"id\":0,\"ok\":false,\"error\":\"the game UI thread did not pump\"}";
                    send_all(client, timeout, strlen(timeout));
                }
                send_all(client, "\n", 1);
                memmove(line, newline + 1, used - (size_t)(newline + 1 - line) + 1);
                used = strlen(line);
            }
        }
        closesocket(client);
    }
    return 0;
}

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved) {
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(instance);
        CreateThread(NULL, 0, worker, NULL, 0, NULL);
    }
    return TRUE;
}
