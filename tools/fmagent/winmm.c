/* fmagent — introspection payload for Football Manager 27 (Unity 6 / IL2CPP).
 *
 * FM27 ships a winmm.dll proxy in the game directory and its launcher sets
 * WINEDLLOVERRIDES='winmm=n,b', so this DLL is already loaded into the game
 * process. UnityPlayer imports WINMM.dll for waveOut*, which is what makes the
 * slot live. This build keeps every forwarder of the original proxy (winmm.def)
 * and adds one worker thread that resolves the IL2CPP runtime by name and
 * writes a machine-readable map of the game's managed API.
 *
 * Nothing here talks to the network. The output goes to C:\fmagent\ so it can be
 * read back from the guest disk image once the game has run.
 *
 * Build: tools/fmagent/build.sh (mingw-w64, x86_64).
 */

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

#define OUT_DIR "C:\\fmagent"
#define STATUS  OUT_DIR "\\status.txt"
#define CLASSES OUT_DIR "\\api-classes.tsv"
#define METHODS OUT_DIR "\\api-methods.tsv"
#define PROBES  OUT_DIR "\\api-probes.txt"
#define FIELDS  OUT_DIR "\\api-fields.tsv"
#define STATICS OUT_DIR "\\api-statics.tsv"
#define CMD     OUT_DIR "\\cmd.txt"
#define RESP    OUT_DIR "\\resp.txt"
#define BEAT    OUT_DIR "\\heartbeat.txt"

/* ---- IL2CPP runtime surface, resolved from GameAssembly.dll by name ------- */

typedef void *(*fn_domain_get)(void);
typedef void *(*fn_thread_attach)(void *domain);
typedef void (*fn_thread_detach)(void *thread);
typedef void **(*fn_domain_get_assemblies)(void *domain, size_t *count);
typedef void *(*fn_assembly_get_image)(void *assembly);
typedef const char *(*fn_image_get_name)(void *image);
typedef size_t (*fn_image_get_class_count)(void *image);
typedef void *(*fn_image_get_class)(void *image, size_t index);
typedef const char *(*fn_class_get_name)(void *klass);
typedef const char *(*fn_class_get_namespace)(void *klass);
typedef void *(*fn_class_get_methods)(void *klass, void **iter);
typedef const char *(*fn_method_get_name)(void *method);
typedef unsigned int (*fn_method_get_param_count)(void *method);
typedef void *(*fn_class_get_fields)(void *klass, void **iter);
typedef const char *(*fn_field_get_name)(void *field);
typedef void *(*fn_field_get_type)(void *field);
typedef const char *(*fn_type_get_name)(void *type);
typedef void *(*fn_class_from_type)(void *type);
typedef int (*fn_class_is_valuetype)(void *klass);
typedef unsigned int (*fn_field_get_flags)(void *field);
typedef int (*fn_field_get_offset)(void *field);
typedef void (*fn_field_static_get_value)(void *field, void *value);
typedef void *(*fn_object_get_class)(void *object);
typedef void *(*fn_class_get_image)(void *klass);
typedef void *(*fn_class_get_method_from_name)(void *klass, const char *name, int argc);
typedef void *(*fn_runtime_invoke)(void *method, void *obj, void **params, void **exc);
typedef void (*fn_runtime_class_init)(void *klass);
typedef void *(*fn_class_get_type)(void *klass);
typedef void *(*fn_type_get_object)(void *type);

static struct {
    fn_domain_get domain_get;
    fn_thread_attach thread_attach;
    fn_thread_detach thread_detach;
    fn_domain_get_assemblies domain_get_assemblies;
    fn_assembly_get_image assembly_get_image;
    fn_image_get_name image_get_name;
    fn_image_get_class_count image_get_class_count;
    fn_image_get_class image_get_class;
    fn_class_get_name class_get_name;
    fn_class_get_namespace class_get_namespace;
    fn_class_get_methods class_get_methods;
    fn_method_get_name method_get_name;
    fn_method_get_param_count method_get_param_count;
    fn_class_get_fields class_get_fields;
    fn_field_get_name field_get_name;
    fn_field_get_type field_get_type;
    fn_type_get_name type_get_name;
    fn_class_from_type class_from_type;
    fn_class_is_valuetype class_is_valuetype;
    fn_field_get_flags field_get_flags;
    fn_field_get_offset field_get_offset;
    fn_field_static_get_value field_static_get_value;
    fn_object_get_class object_get_class;
    fn_class_get_image class_get_image;
    fn_class_get_method_from_name class_get_method_from_name;
    fn_runtime_invoke runtime_invoke;
    fn_runtime_class_init runtime_class_init;
    fn_class_get_type class_get_type;
    fn_type_get_object type_get_object;
} rt;

static FILE *status_stream;
static volatile LONG started;

static void say(const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    if (status_stream) {
        vfprintf(status_stream, fmt, ap);
        fputc('\n', status_stream);
        fflush(status_stream);
    }
    va_end(ap);
}

static int resolve_runtime(HMODULE gameassembly) {
    struct {
        const char *name;
        void **slot;
    } symbols[] = {
        {"il2cpp_domain_get", (void **)&rt.domain_get},
        {"il2cpp_thread_attach", (void **)&rt.thread_attach},
        {"il2cpp_thread_detach", (void **)&rt.thread_detach},
        {"il2cpp_domain_get_assemblies", (void **)&rt.domain_get_assemblies},
        {"il2cpp_assembly_get_image", (void **)&rt.assembly_get_image},
        {"il2cpp_image_get_name", (void **)&rt.image_get_name},
        {"il2cpp_image_get_class_count", (void **)&rt.image_get_class_count},
        {"il2cpp_image_get_class", (void **)&rt.image_get_class},
        {"il2cpp_class_get_name", (void **)&rt.class_get_name},
        {"il2cpp_class_get_namespace", (void **)&rt.class_get_namespace},
        {"il2cpp_class_get_methods", (void **)&rt.class_get_methods},
        {"il2cpp_method_get_name", (void **)&rt.method_get_name},
        {"il2cpp_method_get_param_count", (void **)&rt.method_get_param_count},
        {"il2cpp_class_get_fields", (void **)&rt.class_get_fields},
        {"il2cpp_field_get_name", (void **)&rt.field_get_name},
        {"il2cpp_field_get_type", (void **)&rt.field_get_type},
        {"il2cpp_type_get_name", (void **)&rt.type_get_name},
        {"il2cpp_class_from_type", (void **)&rt.class_from_type},
        {"il2cpp_class_is_valuetype", (void **)&rt.class_is_valuetype},
        {"il2cpp_field_get_flags", (void **)&rt.field_get_flags},
        {"il2cpp_field_get_offset", (void **)&rt.field_get_offset},
        {"il2cpp_field_static_get_value", (void **)&rt.field_static_get_value},
        {"il2cpp_object_get_class", (void **)&rt.object_get_class},
        {"il2cpp_class_get_image", (void **)&rt.class_get_image},
        {"il2cpp_class_get_method_from_name", (void **)&rt.class_get_method_from_name},
        {"il2cpp_runtime_invoke", (void **)&rt.runtime_invoke},
        {"il2cpp_runtime_class_init", (void **)&rt.runtime_class_init},
        {"il2cpp_class_get_type", (void **)&rt.class_get_type},
        {"il2cpp_type_get_object", (void **)&rt.type_get_object},
    };
    int missing = 0;
    for (size_t i = 0; i < sizeof symbols / sizeof symbols[0]; i++) {
        *symbols[i].slot = (void *)GetProcAddress(gameassembly, symbols[i].name);
        if (!*symbols[i].slot) {
            say("missing export: %s", symbols[i].name);
            missing++;
        }
    }
    return missing == 0;
}

/* ---- dump --------------------------------------------------------------- */

#define PROBE_MAX 8

static const char *probe_methods[PROBE_MAX] = {
    /* EventFmx* are event ids, not methods; these are the real entry points found in
     * the first dump (see api-methods.tsv). */
    "ContinueGame",
    "SetTacticInstructions",
    "SetTacticsMode",
    "ConfirmTeamSelection",
    "ChooseFormation",
    "ProceedToContractNegotiations",
};

static void sanitise(char *text) {
    for (; *text; text++)
        if (*text == '\t' || *text == '\n' || *text == '\r') *text = ' ';
}

/* ---- class index and live instance discovery ----------------------------- */

#define INDEX_MAX 24000

typedef struct {
    char *full;
    void *klass;
} entry;

static entry index_[INDEX_MAX];
static int index_count;

static int index_add(const char *ns, const char *name, void *klass) {
    if (index_count >= INDEX_MAX) return 0;
    size_t ns_len = ns ? strlen(ns) : 0;
    size_t name_len = strlen(name);
    char *full = (char *)malloc(ns_len + name_len + 2);
    if (!full) return 0;
    if (ns_len) {
        memcpy(full, ns, ns_len);
        full[ns_len] = '.';
        memcpy(full + ns_len + 1, name, name_len + 1);
    } else {
        memcpy(full, name, name_len + 1);
    }
    index_[index_count].full = full;
    index_[index_count].klass = klass;
    index_count++;
    return 1;
}

static void *index_find(const char *full) {
    for (int i = 0; i < index_count; i++)
        if (strcmp(index_[i].full, full) == 0) return index_[i].klass;
    return NULL;
}


static void *invoke_static(void *klass, const char *method_name, void **result) {
    if (!rt.class_get_method_from_name || !rt.runtime_invoke) return NULL;
    void *method = rt.class_get_method_from_name(klass, method_name, 0);
    if (!method) return NULL;
    /* Deliberately no il2cpp_runtime_class_init: it runs the class's static constructor,
     * which is arbitrary game code and belongs to the main thread. Calling it from here
     * while the game loads a session crashed FM27 inside Wine's winmm. */
    void *exception = NULL;
    void *value = rt.runtime_invoke(method, NULL, NULL, &exception);
    if (exception) return NULL;
    if (result) *result = value;
    return method;
}

static void *find_component(void *klass) {
    void *object_class = index_find("UnityEngine.Object");
    if (!object_class || !rt.class_get_type || !rt.type_get_object) return NULL;
    void *type = rt.type_get_object(rt.class_get_type(klass));
    if (!type) return NULL;
    void **args = (void **)&type;
    void *exception = NULL;
    void *value = rt.runtime_invoke(
        rt.class_get_method_from_name(object_class, "FindObjectOfType", 1), NULL, args, &exception);
    if (exception) return NULL;
    return value;
}

static void discover_instances(FILE *out) {
#ifdef FMAGENT_INVOKE
    /* Opt-in only, and never during a session load: see the note in invoke_static. */
    static const char *watch[][2] = {
        {"", "GameModules"},
        {"FM.UI", "ContinueManagerModule"},
        {"FM.UI", "GlobalGameModule"},
        {"FM.UI", "GameBackgroundModule"},
        {"FM.UI", "HeartbeatHandlerModule"},
        {"FM.UI", "NewsActionHandlerModule"},
        {"FM.Match", "Match"},
    };
    static const char *accessors[] = {"get_Instance", "get_Current", "Get", "get_InstanceOrNull"};
    for (size_t i = 0; i < sizeof watch / sizeof watch[0]; i++) {
        char full[128];
        snprintf(full, sizeof full, "%s%s%s", watch[i][0][0] ? watch[i][0] : "",
                 watch[i][0][0] ? "." : "", watch[i][1]);
        void *klass = index_find(full);
        if (!klass) {
            say("instance %s: class not found", full);
            continue;
        }
        void *value = NULL;
        const char *via = NULL;
        for (size_t a = 0; a < sizeof accessors / sizeof accessors[0] && !value; a++) {
            if (invoke_static(klass, accessors[a], &value) && value) via = accessors[a];
        }
        if (value && out)
            fprintf(out, "%s\t%s\t%p\n", full, via ? via : "?", value);
        say("instance %s: %s", full, value ? (via ? via : "?") : "not live yet");
    }
#else
    (void)out;
#endif
}

static int watch_class(const char *name) {
    static const char *interesting[] = {
        "GameModules", "IGameModule", "Game", "GameInstance", "GlobalGameModule",
        "Database", "DatabaseManager", "Session", "Context", "EventDispatcher",
        "Bindable", "Root", "App", "Screen", "UIManager", "Settings",
    };
    if (strstr(name, "Module")) return 1;
    for (size_t i = 0; i < sizeof interesting / sizeof interesting[0]; i++)
        if (strcmp(name, interesting[i]) == 0) return 1;
    return 0;
}

static void dump_api(void) {
    size_t assembly_count = 0;
    void *domain = rt.domain_get();
    void **assemblies = rt.domain_get_assemblies(domain, &assembly_count);
    if (!assemblies) {
        say("no assemblies");
        return;
    }
    rt.thread_attach(domain);

    FILE *classes = fopen(CLASSES, "w");
    FILE *methods = fopen(METHODS, "w");
    FILE *probes = fopen(PROBES, "w");
    FILE *fields = fopen(FIELDS, "w");
    FILE *statics = fopen(STATICS, "w");
    if (!classes || !methods || !probes || !fields || !statics) {
        say("cannot write output files (errno %lu)", GetLastError());
        if (classes) fclose(classes);
        if (methods) fclose(methods);
        if (probes) fclose(probes);
        if (fields) fclose(fields);
        if (statics) fclose(statics);
        return;
    }

    say("assemblies: %zu", assembly_count);
    fprintf(probes, "# method\tclass\tparams\tpointer\n");

    unsigned long long class_total = 0, method_total = 0, field_total = 0;
    int probes_found = 0;

    for (size_t a = 0; a < assembly_count; a++) {
        void *image = rt.assembly_get_image(assemblies[a]);
        if (!image) continue;
        const char *image_name = rt.image_get_name(image);
        size_t class_count = rt.image_get_class_count(image);
        say("image %s: %zu classes", image_name ? image_name : "?", class_count);

        for (size_t c = 0; c < class_count; c++) {
            void *klass = rt.image_get_class(image, c);
            if (!klass) continue;
            const char *ns = rt.class_get_namespace(klass);
            const char *name = rt.class_get_name(klass);
            if (!name) continue;
            index_add(ns, name, klass);

            unsigned int method_count = 0, field_count = 0;
            void *iter = NULL;
            void *method;
            while ((method = rt.class_get_methods(klass, &iter)) != NULL) {
                const char *method_name = rt.method_get_name(method);
                if (!method_name) continue;
                method_count++;
                /* methodPointer is the first field of MethodInfo */
                void *code = *(void **)method;
                fprintf(methods, "%s\t%s%s%s\t%s\t%u\t%p\n",
                        image_name ? image_name : "?",
                        ns && *ns ? ns : "", ns && *ns ? "." : "", name,
                        method_name, rt.method_get_param_count(method), code);
                for (int p = 0; p < PROBE_MAX; p++) {
                    if (!probe_methods[p] || strcmp(method_name, probe_methods[p]) != 0)
                        continue;
                    fprintf(probes, "%s\t%s%s%s\t%u\t%p\n", method_name,
                            ns && *ns ? ns : "", ns && *ns ? "." : "", name,
                            rt.method_get_param_count(method), code);
                    probes_found++;
                    probe_methods[p] = NULL;
                }
            }
            iter = NULL;
            void *field;
            while ((field = rt.class_get_fields(klass, &iter)) != NULL) {
                const char *field_name = rt.field_get_name(field);
                if (!field_name) continue;
                field_count++;

                unsigned int flags = rt.field_get_flags ? rt.field_get_flags(field) : 0;
                int offset = rt.field_get_offset ? rt.field_get_offset(field) : -1;
                if (fields)
                    fprintf(fields, "%s\t%s%s%s\t%s\t0x%x\t%d\n",
                            image_name ? image_name : "?",
                            ns && *ns ? ns : "", ns && *ns ? "." : "", name,
                            field_name, flags, offset);

                /* Static, non-const reference fields: the game's singletons and module
                 * registry live here. Read the pointer, never call anything. */
                if (!statics || !(flags & 0x0010) || (flags & 0x0040)) continue;
                if (!watch_class(name)) continue;
                void *field_type = rt.field_get_type ? rt.field_get_type(field) : NULL;
                void *value = NULL;
                if (rt.field_static_get_value) rt.field_static_get_value(field, &value);
                if (!value || (uintptr_t)value < 0x10000) continue;
                void *field_class =
                    field_type && rt.class_from_type ? rt.class_from_type(field_type) : NULL;
                if (field_class && rt.class_is_valuetype && rt.class_is_valuetype(field_class))
                    continue;
                void *concrete = rt.object_get_class ? rt.object_get_class(value) : NULL;
                const char *concrete_name = concrete && rt.class_get_name
                                                ? rt.class_get_name(concrete)
                                                : "?";
                const char *concrete_ns =
                    concrete && rt.class_get_namespace ? rt.class_get_namespace(concrete) : "";
                fprintf(statics, "%s\t%s%s%s\t%s\t%s%s%s\t%p\n",
                        image_name ? image_name : "?",
                        ns && *ns ? ns : "", ns && *ns ? "." : "", name,
                        field_name,
                        concrete_ns && *concrete_ns ? concrete_ns : "",
                        concrete_ns && *concrete_ns ? "." : "", concrete_name, value);
            }

            fprintf(classes, "%s\t%s\t%s\t%u\t%u\n",
                    image_name ? image_name : "?", ns && *ns ? ns : "", name,
                    method_count, field_count);
            class_total++;
            method_total += method_count;
            field_total += field_count;
        }
    }

    fclose(classes);
    fclose(methods);
    FILE *instances = fopen(OUT_DIR "\\api-instances.tsv", "w");
    discover_instances(instances);
    if (instances) fclose(instances);
    fclose(probes);
    fclose(fields);
    fclose(statics);

    say("done: %llu classes, %llu methods, %llu fields, %d/%d probes",
        class_total, method_total, field_total, probes_found, PROBE_MAX);
}

/* ---- optional live command channel -------------------------------------- */

static int read_all(const char *path, char *buf, size_t size) {
    FILE *f = fopen(path, "rb");
    if (!f) return 0;
    size_t got = fread(buf, 1, size - 1, f);
    fclose(f);
    buf[got] = 0;
    return (int)got;
}

static void handle_command(const char *cmd, FILE *resp) {
    if (strncmp(cmd, "resolve ", 8) == 0) {
        char needle[256];
        snprintf(needle, sizeof needle, "%.240s", cmd + 8);
        sanitise(needle);
        needle[strcspn(needle, "\r\n")] = 0;
        fprintf(resp, "resolve %s\n", needle);
        /* answer from the two dumps rather than touching the runtime again */
        char line[512];
        FILE *f = fopen(METHODS, "r");
        int hits = 0;
        if (f) {
            while (hits < 200 && fgets(line, sizeof line, f)) {
                if (strstr(line, needle)) {
                    fputs(line, resp);
                    hits++;
                }
            }
            fclose(f);
        }
        fprintf(resp, "# %d hits\n", hits);
    } else if (strncmp(cmd, "call ", 5) == 0) {
        char target[128] = {0}, method[96] = {0};
        if (sscanf(cmd + 5, "%127s %95s", target, method) != 2) {
            fprintf(resp, "usage: call <Namespace.Class> <Method>\n");
        } else {
            void *klass = index_find(target);
            if (!klass) {
                fprintf(resp, "class not found: %s\n", target);
            } else {
                void *value = NULL;
                void *found = invoke_static(klass, method, &value);
                if (!found) fprintf(resp, "no static %s.%s() or it threw\n", target, method);
                else fprintf(resp, "ok %s.%s() -> %p\n", target, method, value);
            }
        }
    } else if (strncmp(cmd, "ping", 4) == 0) {
        fprintf(resp, "pong %lu\n", GetTickCount());
    } else {
        fprintf(resp, "unknown command\n");
    }
    fflush(resp);
}

static DWORD WINAPI worker(void *unused) {
    (void)unused;
    CreateDirectoryA(OUT_DIR, NULL);
#ifdef FMAGENT_THREAD_ONLY
    /* Bisect build: prove that a bare thread in the process is harmless. */
    FILE *marker = fopen(OUT_DIR "\\thread.txt", "w");
    if (marker) {
        fprintf(marker, "thread ran in pid %lu\n", GetCurrentProcessId());
        fclose(marker);
    }
    Sleep(8000);
    return 0;
#endif
    /* AppInit_DLLs loads this into every process of the prefix, so early output goes to a
     * per-process file; only the process that actually hosts GameAssembly owns status.txt. */
    char early[64];
    snprintf(early, sizeof early, OUT_DIR "\\procs\\%lu.txt", GetCurrentProcessId());
    CreateDirectoryA(OUT_DIR "\\procs", NULL);
    status_stream = fopen(early, "w");
    if (!status_stream) return 0;

    say("fmagent up: pid %lu, %lu-bit", GetCurrentProcessId(), sizeof(void *) * 8);

    HMODULE gameassembly = NULL;
    for (int i = 0; i < 600; i++) { /* up to two minutes */
        gameassembly = GetModuleHandleA("GameAssembly.dll");
        if (gameassembly && rt.domain_get == NULL && resolve_runtime(gameassembly)) break;
        if (gameassembly && rt.domain_get && rt.domain_get() != NULL) break;
        gameassembly = NULL;
        Sleep(200);
    }
    if (!gameassembly) {
        say("GameAssembly.dll never became ready");
        return 0;
    }
    fclose(status_stream);
    status_stream = fopen(STATUS, "w");
    say("GameAssembly.dll at %p (pid %lu)", (void *)gameassembly, GetCurrentProcessId());
    Sleep(2000); /* let il2cpp finish its own start-up */

    unsigned long long started_at = GetTickCount64();
    dump_api();
    say("dump took %llu ms", GetTickCount64() - started_at);

    FILE *beat = fopen(BEAT, "w");
    if (beat) {
        fprintf(beat, "ready %lu\n", GetTickCount());
        fclose(beat);
    }

    /* Command channel over files. Useful once the host shares a directory with
     * the guest; inert otherwise. */
    char last[256] = {0}, now[256];
    int tick = 0;
    for (;;) {
        if (++tick == 60 && rt.thread_detach) {
            /* Metadata is dumped; stop touching the runtime and leave the GC's thread
             * list alone for the rest of the session. */
            rt.thread_detach(NULL);
            say("thread detached");
        }
        if (read_all(CMD, now, sizeof now) > 0 && strcmp(now, last) != 0) {
            memcpy(last, now, sizeof last);
            FILE *resp = fopen(RESP, "w");
            if (resp) {
                handle_command(now, resp);
                fclose(resp);
            }
        }
        Sleep(1000);
    }
    return 0;
}

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved) {
    (void)instance;
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
#ifndef FMAGENT_STUB
        if (InterlockedExchange(&started, 1) == 0) {
            DisableThreadLibraryCalls(instance);
            CreateThread(NULL, 0, worker, NULL, 0, NULL);
        }
#else
        (void)started;
        DisableThreadLibraryCalls(instance);
#endif
    }
    return TRUE;
}
