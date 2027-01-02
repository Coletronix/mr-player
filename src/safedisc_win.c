/*
 * mrplayer_cd32.dll — 32-bit Windows virtual CD-ROM & SafeDisc user-mode compatibility shim.
 *
 * Mirrors Mr. Player's Linux `src/virtual_cd.rs` + SafeDiscShim:
 *   1. Answers SafeDisc's defunct `secdrv.sys` user-mode IOCTL protocol (no kernel driver or admin needed).
 *   2. Presents the user's own ISO image + `bad-sectors.txt` as a faithful CD-ROM drive for raw/SCSI reads
 *      so the game's unmodified disc check runs against the user's own disc dump.
 */
#define _CRT_SECURE_NO_WARNINGS
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>

#define SECTOR_SIZE 2048u
#define RAW_SECTOR_SIZE 2352u
#define LEAD_IN 150u

#define IOCTL_SECDRV_MAIN              0xEF002407u
#define IOCTL_CDROM_READ_TOC           0x00024000u
#define IOCTL_CDROM_RAW_READ           0x0002403Eu
#define IOCTL_CDROM_GET_DRIVE_GEOMETRY 0x0002404Cu
#define IOCTL_CDROM_CHECK_VERIFY       0x00024800u
#define IOCTL_CDROM_MEDIA_REMOVAL      0x00024804u
#define IOCTL_STORAGE_CHECK_VERIFY     0x002D4800u
#define IOCTL_STORAGE_MEDIA_REMOVAL    0x002D4804u
#define IOCTL_STORAGE_CHECK_VERIFY2    0x002D0800u
#define IOCTL_DISK_GET_DRIVE_GEOMETRY  0x00070000u
#define IOCTL_SCSI_GET_ADDRESS         0x00041018u
#define IOCTL_SCSI_PASS_THROUGH        0x0004D004u
#define IOCTL_SCSI_PASS_THROUGH_DIRECT 0x0004D014u

#ifndef STATUS_SUCCESS
#define STATUS_SUCCESS ((NTSTATUS)0x00000000L)
#endif
#ifndef STATUS_UNSUCCESSFUL
#define STATUS_UNSUCCESSFUL ((NTSTATUS)0xC0000001L)
#endif
#ifndef STATUS_DEVICE_DATA_ERROR
#define STATUS_DEVICE_DATA_ERROR ((NTSTATUS)0xC000009CL)
#endif

typedef struct { uint32_t first; uint32_t last; } BadRange;

static HMODULE g_self = NULL;
static wchar_t g_self_path[MAX_PATH];
static wchar_t g_iso_path[MAX_PATH];
static wchar_t g_dgvoodoo_dir[MAX_PATH];
static wchar_t g_cd_drive_upper = 0; /* e.g. L'D' or L'F' */
static uint32_t g_total_sectors = 0;
static BadRange *g_bad = NULL;
static size_t g_bad_count = 0;
static CRITICAL_SECTION g_lock;
static LONG g_hooks_installed = 0;
static LONG g_dgv_preloaded = 0;
static int g_is_helper_proc = 0;
static HANDLE g_log_file = INVALID_HANDLE_VALUE;

#define MAX_TRACKED 32
static HANDLE g_secdrv_handles[MAX_TRACKED];
static HANDLE g_cd_handles[MAX_TRACKED];

static void log_msg(const char *fmt, ...) {
    if (g_log_file == INVALID_HANDLE_VALUE) return;
    char buf[1024];
    va_list ap;
    va_start(ap, fmt);
    int n = _vsnprintf(buf, sizeof(buf) - 2, fmt, ap);
    va_end(ap);
    if (n <= 0) return;
    buf[n++] = '\r';
    buf[n++] = '\n';
    DWORD written = 0;
    WriteFile(g_log_file, buf, (DWORD)n, &written, NULL);
}

static int cmp_range(const void *a, const void *b) {
    const BadRange *ra = (const BadRange *)a;
    const BadRange *rb = (const BadRange *)b;
    if (ra->first < rb->first) return -1;
    if (ra->first > rb->first) return 1;
    return 0;
}

static int is_bad_sector(uint32_t sector) {
    size_t lo = 0, hi = g_bad_count;
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        if (g_bad[mid].first <= sector) lo = mid + 1;
        else hi = mid;
    }
    return (lo > 0 && sector <= g_bad[lo - 1].last);
}

static void load_config(void) {
    wchar_t log_path[MAX_PATH];
    if (GetEnvironmentVariableW(L"MRPLAYER_CD_LOG", log_path, MAX_PATH) > 0) {
        g_log_file = CreateFileW(log_path, FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE,
                                 NULL, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    }

    if (GetEnvironmentVariableW(L"MRPLAYER_DGVOODOO_DIR", g_dgvoodoo_dir, MAX_PATH) == 0) {
        g_dgvoodoo_dir[0] = 0;
    }

    wchar_t exe_path[MAX_PATH];
    if (GetModuleFileNameW(NULL, exe_path, MAX_PATH) > 0) {
        const wchar_t *p = exe_path;
        for (const wchar_t *q = exe_path; *q; q++) {
            if (*q == L'\\' || *q == L'/') p = q + 1;
        }
        if (_wcsicmp(p, L"clokspl.exe") == 0) g_is_helper_proc = 1;
    }

    wchar_t drive_env[16];
    if (GetEnvironmentVariableW(L"MRPLAYER_CD_DRIVE", drive_env, 16) > 0) {
        wchar_t c = drive_env[0];
        if (c >= L'a' && c <= L'z') c = (wchar_t)(c - L'a' + L'A');
        if (c >= L'A' && c <= L'Z') g_cd_drive_upper = c;
    }

    if (GetEnvironmentVariableW(L"MRPLAYER_CD_IMAGE", g_iso_path, MAX_PATH) > 0) {
        WIN32_FILE_ATTRIBUTE_DATA fad;
        if (GetFileAttributesExW(g_iso_path, GetFileExInfoStandard, &fad)) {
            uint64_t sz = ((uint64_t)fad.nFileSizeHigh << 32) | fad.nFileSizeLow;
            g_total_sectors = (uint32_t)(sz / SECTOR_SIZE);
        }
    }

    wchar_t bad_path[MAX_PATH];
    if (GetEnvironmentVariableW(L"MRPLAYER_CD_BAD_SECTORS", bad_path, MAX_PATH) > 0) {
        HANDLE hf = CreateFileW(bad_path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
        if (hf != INVALID_HANDLE_VALUE) {
            DWORD sz = GetFileSize(hf, NULL);
            if (sz > 0 && sz < 8 * 1024 * 1024) {
                char *txt = (char *)HeapAlloc(GetProcessHeap(), 0, sz + 1);
                DWORD rd = 0;
                if (txt && ReadFile(hf, txt, sz, &rd, NULL)) {
                    txt[rd] = 0;
                    size_t cap = 256;
                    g_bad = (BadRange *)HeapAlloc(GetProcessHeap(), 0, cap * sizeof(BadRange));
                    char *p = txt;
                    while (*p) {
                        while (*p == ' ' || *p == '\t' || *p == '\r' || *p == '\n') p++;
                        if (!*p) break;
                        char *end1 = NULL;
                        unsigned long f = strtoul(p, &end1, 10);
                        if (end1 == p) {
                            while (*p && *p != '\n') p++;
                            continue;
                        }
                        p = end1;
                        while (*p == ' ' || *p == '\t') p++;
                        unsigned long l = f;
                        if (*p >= '0' && *p <= '9') {
                            char *end2 = NULL;
                            l = strtoul(p, &end2, 10);
                            p = end2;
                        }
                        while (*p && *p != '\n') p++;
                        if (g_bad_count == cap) {
                            cap *= 2;
                            g_bad = (BadRange *)HeapReAlloc(GetProcessHeap(), 0, g_bad, cap * sizeof(BadRange));
                        }
                        g_bad[g_bad_count].first = (uint32_t)f;
                        g_bad[g_bad_count].last = (uint32_t)(l >= f ? l : f);
                        g_bad_count++;
                    }
                    if (g_bad_count > 1) qsort(g_bad, g_bad_count, sizeof(BadRange), cmp_range);
                }
                if (txt) HeapFree(GetProcessHeap(), 0, txt);
            }
            CloseHandle(hf);
        }
    }
    log_msg("[pid=%lu] config loaded: drive=%c sectors=%u bad_ranges=%u",
            GetCurrentProcessId(), g_cd_drive_upper ? (char)g_cd_drive_upper : '?',
            g_total_sectors, (unsigned)g_bad_count);
}

static void track_add(HANDLE *arr, HANDLE h) {
    EnterCriticalSection(&g_lock);
    for (int i = 0; i < MAX_TRACKED; i++) {
        if (arr[i] == NULL || arr[i] == INVALID_HANDLE_VALUE) { arr[i] = h; break; }
    }
    LeaveCriticalSection(&g_lock);
}

static int track_has(HANDLE *arr, HANDLE h) {
    int found = 0;
    EnterCriticalSection(&g_lock);
    for (int i = 0; i < MAX_TRACKED; i++) {
        if (arr[i] == h) { found = 1; break; }
    }
    LeaveCriticalSection(&g_lock);
    return found;
}

static void track_remove(HANDLE *arr, HANDLE h) {
    EnterCriticalSection(&g_lock);
    for (int i = 0; i < MAX_TRACKED; i++) {
        if (arr[i] == h) arr[i] = NULL;
    }
    LeaveCriticalSection(&g_lock);
}

/* ==================== Minimal 32-bit x86 Hotpatch Engine ==================== */

static int x86_insn_len(const uint8_t *p) {
    uint8_t b = p[0];
    if (b == 0x8B && p[1] == 0xFF) return 2;           /* mov edi, edi */
    if (b == 0x8B && p[1] == 0xEC) return 2;           /* mov ebp, esp */
    if (b == 0x55 || b == 0x53 || b == 0x56 || b == 0x57 || b == 0x50 || b == 0x51 || b == 0x52 || b == 0x90) return 1;
    if (b == 0x6A) return 2;                           /* push imm8 */
    if (b == 0x68) return 5;                           /* push imm32 */
    if (b >= 0xB8 && b <= 0xBF) return 5;              /* mov r32, imm32 */
    if (b == 0xE9 || b == 0xE8) return 5;              /* jmp/call rel32 */
    if (b == 0xFF && (p[1] == 0x25 || p[1] == 0x15)) return 6; /* jmp/call [imm32] */
    if (b == 0x83 && (p[1] & 0xC0) == 0xC0) return 3;  /* add/sub/cmp r32, imm8 */
    if (b == 0x81 && (p[1] & 0xC0) == 0xC0) return 6;  /* add/sub r32, imm32 */
    if (b == 0x33 && (p[1] & 0xC0) == 0xC0) return 2;  /* xor r32, r32 */
    if (b == 0x3B && (p[1] & 0xC0) == 0xC0) return 2;  /* cmp r32, r32 */
    if (b == 0x89 && (p[1] & 0xC0) == 0xC0) return 2;  /* mov r32, r32 */
    if (b == 0x8B && (p[1] & 0xC0) == 0xC0) return 2;  /* mov r32, r32 */
    if (b == 0x8B && (p[1] & 0xC7) == 0x44 && p[2] == 0x24) return 4; /* mov r32, [esp+imm8] */
    if (b == 0x8B && (p[1] & 0xC7) == 0x45) return 3;  /* mov r32, [ebp+imm8] */
    if (b == 0xA1 || b == 0xA3) return 5;              /* mov eax, [imm32] */
    if (b == 0x64 && p[1] == 0xA1) return 6;           /* mov eax, fs:[imm32] */
    if (b == 0x64 && p[1] == 0xFF && p[2] == 0x15) return 7; /* call fs:[imm32] */
    if (b == 0xFF && p[1] == 0xD2) return 2;           /* call edx */
    if (b == 0xEB) return 2;                           /* jmp rel8 */
    return 0;
}

static int install_hook(void *target, void *detour, void **out_tramp) {
    if (!target || !detour || !out_tramp) return 0;
    uint8_t *src = (uint8_t *)target;

    /* Follow JMP [imm32] import stub (common in kernel32 forwarding to kernelbase!) */
    if (src[0] == 0xFF && src[1] == 0x25) {
        void **slot = *(void ***)(src + 2);
        if (slot && *slot) src = (uint8_t *)(*slot);
    } else if (src[0] == 0xE9) {
        int32_t rel = *(int32_t *)(src + 1);
        src = src + 5 + rel;
    }

    int stolen = 0;
    while (stolen < 5) {
        int len = x86_insn_len(src + stolen);
        if (len <= 0) {
            log_msg("hook skip: unsupported opcode %02X %02X %02X at %p",
                    src[stolen], src[stolen + 1], src[stolen + 2], src);
            return 0;
        }
        stolen += len;
    }

    uint8_t *tramp = (uint8_t *)VirtualAlloc(NULL, 32, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    if (!tramp) return 0;
    memcpy(tramp, src, (size_t)stolen);

    /* Relocate E8/E9 if stolen */
    int pos = 0;
    while (pos < stolen) {
        int len = x86_insn_len(src + pos);
        if ((src[pos] == 0xE8 || src[pos] == 0xE9) && len == 5) {
            int32_t old_rel = *(int32_t *)(src + pos + 1);
            uint8_t *abs_dst = src + pos + 5 + old_rel;
            *(int32_t *)(tramp + pos + 1) = (int32_t)(abs_dst - (tramp + pos + 5));
        }
        pos += len;
    }

    tramp[stolen] = 0xE9;
    *(int32_t *)(tramp + stolen + 1) = (int32_t)((src + stolen) - (tramp + stolen + 5));

    DWORD old_prot = 0;
    if (!VirtualProtect(src, (size_t)stolen, PAGE_EXECUTE_READWRITE, &old_prot)) {
        VirtualFree(tramp, 0, MEM_RELEASE);
        return 0;
    }
    src[0] = 0xE9;
    *(int32_t *)(src + 1) = (int32_t)((uint8_t *)detour - (src + 5));
    for (int i = 5; i < stolen; i++) src[i] = 0x90;
    VirtualProtect(src, (size_t)stolen, old_prot, &old_prot);
    FlushInstructionCache(GetCurrentProcess(), src, (size_t)stolen);

    *out_tramp = tramp;
    return 1;
}

/* ==================== SafeDisc secdrv Protocol ==================== */

typedef struct {
    DWORD VersionMajor;
    DWORD VersionMinor;
    DWORD VersionPatch;
    DWORD Command;
    DWORD VerificationData[0x100];
    DWORD ExtraDataSize;
    DWORD ExtraData[0x40];
} SecdrvIn;

typedef struct {
    DWORD VersionMajor;
    DWORD VersionMinor;
    DWORD VersionPatch;
    DWORD VerificationData[0x100];
    DWORD ExtraDataSize;
    DWORD ExtraData[0x80];
} SecdrvOut;

static void build_verification_data(DWORD vd[0x100]) {
    DWORD cur = 0xF367AC7Fu;
    vd[0] = *(volatile DWORD *)0x7FFE0320u;
    for (int i = 3; i > 0; --i) {
        cur = 0x361962E9u - 0x0D5ACB1Bu * cur;
        vd[i] = cur;
        vd[0] ^= cur;
    }
}

static BOOL handle_secdrv_ioctl(void *in_buf, DWORD in_len, void *out_buf, DWORD out_len) {
    if (!in_buf || !out_buf) return FALSE;
    if (in_len != sizeof(SecdrvIn)) return FALSE;
    if (out_len != sizeof(SecdrvOut) && out_len != 0xC18u) return FALSE;

    SecdrvIn *inb = (SecdrvIn *)in_buf;
    SecdrvOut *outb = (SecdrvOut *)out_buf;
    outb->VersionMajor = 4;
    outb->VersionMinor = 3;
    outb->VersionPatch = 86;

    switch (inb->Command) {
        case 0x3C: /* GetDebugRegisterInfo */
            outb->ExtraDataSize = 4; outb->ExtraData[0] = 0x400; break;
        case 0x3D: /* GetIdtInfo */
            outb->ExtraDataSize = 4; outb->ExtraData[0] = 0x2C8; break;
        case 0x3E: /* SetupVerification */
            outb->ExtraDataSize = 4; outb->ExtraData[0] = 0x5278D11Bu; break;
        case 0x3F:
            if (out_len != 0xC18u || inb->ExtraData[0] > 0x60) return FALSE;
            outb->ExtraDataSize = 4; outb->ExtraData[0] = 0; break;
        case 0x40:
            if (out_len != 0xC18u || !inb->ExtraData[0] || !inb->ExtraData[1]) return FALSE;
            outb->ExtraDataSize = 4;
            outb->ExtraData[0] = (inb->ExtraData[1] <= 0x80) ? 0x56791283u : 0x587C1284u;
            break;
        case 0x41:
            if (out_len != 0xC18u || !(inb->ExtraData[0] & 0xFF)) return FALSE;
            outb->ExtraDataSize = 4; break;
        case 0x42:
            return FALSE;
        case 0x43:
            if (inb->ExtraData[0] != 0x98A64100u || inb->ExtraData[1] > 7 || inb->ExtraData[1] == 4) return FALSE;
            outb->ExtraDataSize = 4; outb->ExtraData[0] = 0; break;
        default:
            log_msg("unhandled secdrv command 0x%X", inb->Command);
            return FALSE;
    }
    build_verification_data(outb->VerificationData);
    log_msg("secdrv cmd=0x%X -> OK", inb->Command);
    return TRUE;
}

/* ==================== Virtual CD-ROM / SCSI Emulation ==================== */

typedef BOOL (WINAPI *ReadFile_t)(HANDLE, LPVOID, DWORD, LPDWORD, LPOVERLAPPED);
static ReadFile_t orig_ReadFile = NULL;

static void to_msf(uint32_t frame, uint8_t out[3]) {
    out[0] = (uint8_t)(frame / 75u / 60u);
    out[1] = (uint8_t)((frame / 75u) % 60u);
    out[2] = (uint8_t)(frame % 75u);
}

static uint32_t from_msf(uint8_t m, uint8_t s, uint8_t f) {
    uint32_t fr = ((uint32_t)m * 60u + (uint32_t)s) * 75u + (uint32_t)f;
    return fr > LEAD_IN ? fr - LEAD_IN : 0;
}

static int read_raw_sector(HANDLE iso, uint32_t sector, uint8_t raw[RAW_SECTOR_SIZE]) {
    if (sector >= g_total_sectors || is_bad_sector(sector)) return 0;
    memset(raw, 0, RAW_SECTOR_SIZE);
    memset(raw + 1, 0xFF, 10);
    uint8_t msf[3];
    to_msf(sector + LEAD_IN, msf);
    for (int i = 0; i < 3; i++) raw[12 + i] = (uint8_t)((msf[i] / 10u) * 16u + (msf[i] % 10u));
    raw[15] = 1;
    LARGE_INTEGER off;
    off.QuadPart = (LONGLONG)sector * (LONGLONG)SECTOR_SIZE;
    if (!SetFilePointerEx(iso, off, NULL, FILE_BEGIN)) return 0;
    DWORD rd = 0;
    if (!orig_ReadFile(iso, raw + 16, SECTOR_SIZE, &rd, NULL) || rd != SECTOR_SIZE) return 0;
    return 1;
}

static uint32_t be32(const uint8_t *p) {
    return ((uint32_t)p[0] << 24) | ((uint32_t)p[1] << 16) | ((uint32_t)p[2] << 8) | p[3];
}

/* Returns 0 on OK (setting *out_len), 1 on SCSI error (setting sense[3]) */
static int run_scsi(HANDLE iso, const uint8_t *cdb, uint8_t cdb_len, uint8_t *data, uint32_t room, uint32_t *out_len, uint8_t sense[3]) {
    uint8_t c[16] = {0};
    memcpy(c, cdb, cdb_len < 16 ? cdb_len : 16);
    *out_len = 0;
    switch (c[0]) {
        case 0x00: case 0x1B: case 0x1E: case 0x2B: case 0xBB:
            return 0;
        case 0x12: { /* INQUIRY */
            uint8_t id[36] = { 5, 0x80, 2, 2, 31, 0, 0, 0 };
            memcpy(id + 8, "MRPLAYERVIRTUAL CD-ROM  1.00", 28);
            uint32_t n = c[4] < 36 ? c[4] : 36;
            if (n > room) n = room;
            memcpy(data, id, n);
            *out_len = n;
            return 0;
        }
        case 0x25: { /* READ CAPACITY */
            if (room < 8) return 0;
            uint32_t last = g_total_sectors > 0 ? g_total_sectors - 1 : 0;
            data[0] = (uint8_t)(last >> 24); data[1] = (uint8_t)(last >> 16);
            data[2] = (uint8_t)(last >> 8);  data[3] = (uint8_t)last;
            data[4] = 0; data[5] = 0; data[6] = 0x08; data[7] = 0x00;
            *out_len = 8;
            return 0;
        }
        case 0x08: case 0x28: case 0xA8: case 0xBE: case 0xB9: {
            uint32_t first = 0, count = 0;
            int raw_mode = 0;
            if (c[0] == 0x08) {
                first = ((uint32_t)(c[1] & 31) << 16) | ((uint32_t)c[2] << 8) | c[3];
                count = c[4];
            } else if (c[0] == 0x28) {
                first = be32(c + 2);
                count = ((uint32_t)c[7] << 8) | c[8];
            } else if (c[0] == 0xA8) {
                first = be32(c + 2);
                count = be32(c + 6);
            } else if (c[0] == 0xBE) {
                first = be32(c + 2);
                count = ((uint32_t)c[6] << 16) | ((uint32_t)c[7] << 8) | c[8];
                raw_mode = ((c[9] & 0xF8) != 0x10);
            } else { /* 0xB9 READ CD MSF */
                first = from_msf(c[3], c[4], c[5]);
                uint32_t end = from_msf(c[6], c[7], c[8]);
                count = end > first ? end - first : 0;
                raw_mode = ((c[9] & 0xF8) != 0x10);
            }
            uint32_t unit = raw_mode ? RAW_SECTOR_SIZE : SECTOR_SIZE;
            if (count * unit > room) count = room / unit;
            uint8_t raw[RAW_SECTOR_SIZE];
            for (uint32_t i = 0; i < count; i++) {
                if (!read_raw_sector(iso, first + i, raw)) {
                    log_msg("SCSI 0x%02X bad sector %u -> sense 03/11/05", c[0], first + i);
                    sense[0] = 3; sense[1] = 0x11; sense[2] = 0x05;
                    return 1;
                }
                memcpy(data + i * unit, raw_mode ? raw : raw + 16, unit);
            }
            *out_len = count * unit;
            return 0;
        }
        case 0x43: { /* READ TOC */
            uint8_t toc[20] = { 0, 18, 1, 1, 0, 0x14, 1, 0, 0, 0, 0, 0, 0, 0x14, 0xAA, 0, 0, 0, 0, 0 };
            if (c[1] & 2) {
                uint8_t m0[3], m1[3];
                to_msf(LEAD_IN, m0);
                to_msf(g_total_sectors + LEAD_IN, m1);
                toc[9] = m0[0]; toc[10] = m0[1]; toc[11] = m0[2];
                toc[17] = m1[0]; toc[18] = m1[1]; toc[19] = m1[2];
            } else {
                toc[16] = (uint8_t)(g_total_sectors >> 24);
                toc[17] = (uint8_t)(g_total_sectors >> 16);
                toc[18] = (uint8_t)(g_total_sectors >> 8);
                toc[19] = (uint8_t)g_total_sectors;
            }
            uint32_t n = 20;
            if (n > room) n = room;
            memcpy(data, toc, n);
            *out_len = n;
            return 0;
        }
        case 0x46: { /* GET CONFIGURATION */
            uint8_t cfg[8] = { 0, 0, 0, 4, 0, 0, 0, 8 };
            uint32_t n = room < 8 ? room : 8;
            memcpy(data, cfg, n);
            *out_len = n;
            return 0;
        }
        default:
            sense[0] = 5; sense[1] = 0x20; sense[2] = 0x00;
            return 1;
    }
}

/* 32-bit SCSI_PASS_THROUGH / SCSI_PASS_THROUGH_DIRECT layouts */
#pragma pack(push, 4)
typedef struct {
    USHORT Length;
    UCHAR ScsiStatus;
    UCHAR PathId;
    UCHAR TargetId;
    UCHAR Lun;
    UCHAR CdbLength;
    UCHAR SenseInfoLength;
    UCHAR DataIn;
    ULONG DataTransferLength;
    ULONG TimeOutValue;
    ULONG DataBufferOffset;
    ULONG SenseInfoOffset;
    UCHAR Cdb[16];
} SPT32;

typedef struct {
    USHORT Length;
    UCHAR ScsiStatus;
    UCHAR PathId;
    UCHAR TargetId;
    UCHAR Lun;
    UCHAR CdbLength;
    UCHAR SenseInfoLength;
    UCHAR DataIn;
    ULONG DataTransferLength;
    ULONG TimeOutValue;
    void *DataBuffer;
    ULONG SenseInfoOffset;
    UCHAR Cdb[16];
} SPTD32;

typedef struct {
    LARGE_INTEGER DiskOffset;
    ULONG SectorCount;
    ULONG TrackMode;
} RAW_READ_INFO32;
#pragma pack(pop)

static void fill_sense(uint8_t *base, ULONG off, UCHAR max_len, const uint8_t sense[3], ULONG buf_len) {
    if (off == 0 || off + 14 > buf_len || max_len < 14) return;
    uint8_t *s = base + off;
    memset(s, 0, max_len < 18 ? max_len : 18);
    s[0] = 0x70;
    s[2] = sense[0];
    s[7] = 10;
    s[12] = sense[1];
    s[13] = sense[2];
}

/* ==================== Win32 API Hooks ==================== */

typedef HMODULE (WINAPI *LoadLibraryA_t)(LPCSTR);
typedef HMODULE (WINAPI *LoadLibraryW_t)(LPCWSTR);
typedef HMODULE (WINAPI *LoadLibraryExA_t)(LPCSTR, HANDLE, DWORD);
typedef HMODULE (WINAPI *LoadLibraryExW_t)(LPCWSTR, HANDLE, DWORD);
typedef HANDLE (WINAPI *CreateFileA_t)(LPCSTR, DWORD, DWORD, LPSECURITY_ATTRIBUTES, DWORD, DWORD, HANDLE);
typedef HANDLE (WINAPI *CreateFileW_t)(LPCWSTR, DWORD, DWORD, LPSECURITY_ATTRIBUTES, DWORD, DWORD, HANDLE);
typedef BOOL (WINAPI *CloseHandle_t)(HANDLE);
typedef BOOL (WINAPI *CreateProcessA_t)(LPCSTR, LPSTR, LPSECURITY_ATTRIBUTES, LPSECURITY_ATTRIBUTES, BOOL, DWORD, LPVOID, LPCSTR, LPSTARTUPINFOA, LPPROCESS_INFORMATION);
typedef BOOL (WINAPI *CreateProcessW_t)(LPCWSTR, LPWSTR, LPSECURITY_ATTRIBUTES, LPSECURITY_ATTRIBUTES, BOOL, DWORD, LPVOID, LPCWSTR, LPSTARTUPINFOW, LPPROCESS_INFORMATION);
typedef NTSTATUS (NTAPI *NtDeviceIoControlFile_t)(HANDLE, HANDLE, PIO_APC_ROUTINE, PVOID, PIO_STATUS_BLOCK, ULONG, PVOID, ULONG, PVOID, ULONG);

static LoadLibraryA_t orig_LoadLibraryA = NULL;
static LoadLibraryW_t orig_LoadLibraryW = NULL;
static LoadLibraryExA_t orig_LoadLibraryExA = NULL;
static LoadLibraryExW_t orig_LoadLibraryExW = NULL;
static CreateFileA_t orig_CreateFileA = NULL;
static CreateFileW_t orig_CreateFileW = NULL;
static CloseHandle_t orig_CloseHandle = NULL;
static CreateProcessA_t orig_CreateProcessA = NULL;
static CreateProcessW_t orig_CreateProcessW = NULL;
static NtDeviceIoControlFile_t orig_NtDeviceIoControlFile = NULL;

static int ends_with_ci_a(const char *s, const char *suf) {
    if (!s) return 0;
    size_t ls = strlen(s), lf = strlen(suf);
    if (ls < lf) return 0;
    return _stricmp(s + ls - lf, suf) == 0;
}

static int ends_with_ci_w(const wchar_t *s, const wchar_t *suf) {
    if (!s) return 0;
    size_t ls = wcslen(s), lf = wcslen(suf);
    if (ls < lf) return 0;
    return _wcsicmp(s + ls - lf, suf) == 0;
}

static int is_secdrv_a(const char *s) {
    return s && (_stricmp(s, "\\\\.\\Secdrv") == 0 || _stricmp(s, "\\\\.\\Global\\SecDrv") == 0);
}

static int is_secdrv_w(const wchar_t *s) {
    return s && (_wcsicmp(s, L"\\\\.\\Secdrv") == 0 || _wcsicmp(s, L"\\\\.\\Global\\SecDrv") == 0);
}

static int is_cd_device_a(const char *s) {
    if (!s || !g_cd_drive_upper) return 0;
    if (_stricmp(s, "\\\\.\\CdRom0") == 0) return 1;
    if (strncmp(s, "\\\\.\\", 4) == 0 && s[4] != 0 && s[5] == ':' && s[6] == 0) {
        char c = s[4];
        if (c >= 'a' && c <= 'z') c = (char)(c - 'a' + 'A');
        return c == (char)g_cd_drive_upper;
    }
    return 0;
}

static int is_cd_device_w(const wchar_t *s) {
    if (!s || !g_cd_drive_upper) return 0;
    if (_wcsicmp(s, L"\\\\.\\CdRom0") == 0) return 1;
    if (wcsncmp(s, L"\\\\.\\", 4) == 0 && s[4] != 0 && s[5] == L':' && s[6] == 0) {
        wchar_t c = s[4];
        if (c >= L'a' && c <= L'z') c = (wchar_t)(c - L'a' + L'A');
        return c == g_cd_drive_upper;
    }
    return 0;
}

static const wchar_t *basename_w(const wchar_t *s) {
    if (!s) return L"";
    const wchar_t *p = s;
    for (const wchar_t *q = s; *q; q++) {
        if (*q == L'\\' || *q == L'/') p = q + 1;
    }
    return p;
}

static const char *basename_a(const char *s) {
    if (!s) return "";
    const char *p = s;
    for (const char *q = s; *q; q++) {
        if (*q == '\\' || *q == '/') p = q + 1;
    }
    return p;
}

static int path_starts_with_dgv_w(const wchar_t *s) {
    if (!s || !g_dgvoodoo_dir[0]) return 0;
    size_t len = wcslen(g_dgvoodoo_dir);
    return _wcsnicmp(s, g_dgvoodoo_dir, len) == 0 && (s[len] == L'\\' || s[len] == L'/');
}

static int resolve_dgvoodoo_dll_w(const wchar_t *name, wchar_t *out, size_t out_cap) {
    if (!name || !g_dgvoodoo_dir[0] || path_starts_with_dgv_w(name)) return 0;
    const wchar_t *base = basename_w(name);
    const wchar_t *canon = NULL;
    if (_wcsicmp(base, L"ddraw.dll") == 0 || _wcsicmp(base, L"ddraw") == 0) canon = L"DDraw.dll";
    else if (_wcsicmp(base, L"d3dimm.dll") == 0 || _wcsicmp(base, L"d3dimm") == 0) canon = L"D3DImm.dll";
    else if (_wcsicmp(base, L"d3d8.dll") == 0 || _wcsicmp(base, L"d3d8") == 0) canon = L"D3D8.dll";
    else if (_wcsicmp(base, L"d3d9.dll") == 0 || _wcsicmp(base, L"d3d9") == 0) canon = L"D3D9.dll";
    if (!canon) return 0;
    _snwprintf(out, out_cap, L"%s\\%s", g_dgvoodoo_dir, canon);
    out[out_cap - 1] = 0;
    return GetFileAttributesW(out) != INVALID_FILE_ATTRIBUTES;
}

static int resolve_dgvoodoo_dll_a(const char *name, wchar_t *out, size_t out_cap) {
    if (!name || !g_dgvoodoo_dir[0]) return 0;
    wchar_t wbuf[MAX_PATH];
    if (MultiByteToWideChar(CP_ACP, 0, name, -1, wbuf, MAX_PATH) <= 0) return 0;
    return resolve_dgvoodoo_dll_w(wbuf, out, out_cap);
}

static int resolve_dgvoodoo_conf_w(const wchar_t *name, wchar_t *out, size_t out_cap) {
    if (!name || !g_dgvoodoo_dir[0] || path_starts_with_dgv_w(name)) return 0;
    const wchar_t *base = basename_w(name);
    if (_wcsicmp(base, L"dgVoodoo.conf") != 0) return 0;
    _snwprintf(out, out_cap, L"%s\\dgVoodoo.conf", g_dgvoodoo_dir);
    out[out_cap - 1] = 0;
    return GetFileAttributesW(out) != INVALID_FILE_ATTRIBUTES;
}

static int resolve_dgvoodoo_conf_a(const char *name, wchar_t *out, size_t out_cap) {
    if (!name || !g_dgvoodoo_dir[0]) return 0;
    const char *base = basename_a(name);
    if (_stricmp(base, "dgVoodoo.conf") != 0) return 0;
    wchar_t wbuf[MAX_PATH];
    if (MultiByteToWideChar(CP_ACP, 0, name, -1, wbuf, MAX_PATH) <= 0) return 0;
    return resolve_dgvoodoo_conf_w(wbuf, out, out_cap);
}

static void ensure_dgvoodoo_preloaded(void) {
    if (!g_dgvoodoo_dir[0] || g_is_helper_proc) return;
    if (InterlockedCompareExchange(&g_dgv_preloaded, 1, 0) != 0) return;
    static const wchar_t *const dlls[] = { L"D3DImm.dll", L"DDraw.dll" };
    for (int i = 0; i < 2; i++) {
        wchar_t full[MAX_PATH];
        _snwprintf(full, MAX_PATH, L"%s\\%s", g_dgvoodoo_dir, dlls[i]);
        full[MAX_PATH - 1] = 0;
        if (GetFileAttributesW(full) != INVALID_FILE_ATTRIBUTES) {
            HMODULE hm = orig_LoadLibraryW(full);
            log_msg("[pid=%lu] preloaded dgVoodoo %ls -> %p", GetCurrentProcessId(), dlls[i], hm);
        }
    }
}

static HMODULE WINAPI hook_LoadLibraryA(LPCSTR name) {
    if (ends_with_ci_a(name, "drvmgt.dll")) {
        log_msg("LoadLibraryA(%s) -> returning self shim", name);
        return g_self;
    }
    ensure_dgvoodoo_preloaded();
    wchar_t redir[MAX_PATH];
    if (resolve_dgvoodoo_dll_a(name, redir, MAX_PATH)) {
        log_msg("LoadLibraryA(%s) -> dgVoodoo redirect", name);
        return orig_LoadLibraryW(redir);
    }
    return orig_LoadLibraryA(name);
}

static HMODULE WINAPI hook_LoadLibraryW(LPCWSTR name) {
    if (ends_with_ci_w(name, L"drvmgt.dll")) {
        log_msg("LoadLibraryW(drvmgt.dll) -> returning self shim");
        return g_self;
    }
    ensure_dgvoodoo_preloaded();
    wchar_t redir[MAX_PATH];
    if (resolve_dgvoodoo_dll_w(name, redir, MAX_PATH)) {
        log_msg("LoadLibraryW -> dgVoodoo redirect");
        return orig_LoadLibraryW(redir);
    }
    return orig_LoadLibraryW(name);
}

static HMODULE WINAPI hook_LoadLibraryExA(LPCSTR name, HANDLE f, DWORD flags) {
    if (ends_with_ci_a(name, "drvmgt.dll")) {
        log_msg("LoadLibraryExA(%s) -> returning self shim", name);
        return g_self;
    }
    ensure_dgvoodoo_preloaded();
    wchar_t redir[MAX_PATH];
    if (resolve_dgvoodoo_dll_a(name, redir, MAX_PATH)) {
        log_msg("LoadLibraryExA(%s) -> dgVoodoo redirect", name);
        return orig_LoadLibraryExW(redir, f, flags & ~0x00000800u);
    }
    return orig_LoadLibraryExA(name, f, flags);
}

static HMODULE WINAPI hook_LoadLibraryExW(LPCWSTR name, HANDLE f, DWORD flags) {
    if (ends_with_ci_w(name, L"drvmgt.dll")) {
        log_msg("LoadLibraryExW(drvmgt.dll) -> returning self shim");
        return g_self;
    }
    ensure_dgvoodoo_preloaded();
    wchar_t redir[MAX_PATH];
    if (resolve_dgvoodoo_dll_w(name, redir, MAX_PATH)) {
        log_msg("LoadLibraryExW -> dgVoodoo redirect");
        return orig_LoadLibraryExW(redir, f, flags & ~0x00000800u);
    }
    return orig_LoadLibraryExW(name, f, flags);
}

static HANDLE open_secdrv_dummy(void) {
    HANDLE h = orig_CreateFileW(L"NUL", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE,
                                NULL, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
    if (h != INVALID_HANDLE_VALUE) track_add(g_secdrv_handles, h);
    log_msg("CreateFile(Secdrv) -> dummy handle %p", h);
    return h;
}

static HANDLE open_virtual_cd(void) {
    if (!g_iso_path[0]) return INVALID_HANDLE_VALUE;
    HANDLE h = orig_CreateFileW(g_iso_path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE,
                                NULL, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
    if (h != INVALID_HANDLE_VALUE) track_add(g_cd_handles, h);
    log_msg("CreateFile(CD device) -> ISO handle %p", h);
    return h;
}

static HANDLE WINAPI hook_CreateFileA(LPCSTR name, DWORD acc, DWORD sh, LPSECURITY_ATTRIBUTES sa, DWORD disp, DWORD fl, HANDLE tmpl) {
    if (is_secdrv_a(name)) return open_secdrv_dummy();
    if (is_cd_device_a(name)) return open_virtual_cd();
    wchar_t conf[MAX_PATH];
    if (resolve_dgvoodoo_conf_a(name, conf, MAX_PATH)) {
        log_msg("CreateFileA(dgVoodoo.conf) -> redirected");
        return orig_CreateFileW(conf, acc, sh, sa, disp, fl, tmpl);
    }
    return orig_CreateFileA(name, acc, sh, sa, disp, fl, tmpl);
}

static HANDLE WINAPI hook_CreateFileW(LPCWSTR name, DWORD acc, DWORD sh, LPSECURITY_ATTRIBUTES sa, DWORD disp, DWORD fl, HANDLE tmpl) {
    if (is_secdrv_w(name)) return open_secdrv_dummy();
    if (is_cd_device_w(name)) return open_virtual_cd();
    wchar_t conf[MAX_PATH];
    if (resolve_dgvoodoo_conf_w(name, conf, MAX_PATH)) {
        log_msg("CreateFileW(dgVoodoo.conf) -> redirected");
        return orig_CreateFileW(conf, acc, sh, sa, disp, fl, tmpl);
    }
    return orig_CreateFileW(name, acc, sh, sa, disp, fl, tmpl);
}

static BOOL WINAPI hook_CloseHandle(HANDLE h) {
    track_remove(g_secdrv_handles, h);
    track_remove(g_cd_handles, h);
    return orig_CloseHandle(h);
}

static BOOL WINAPI hook_ReadFile(HANDLE h, LPVOID buf, DWORD n, LPDWORD out_n, LPOVERLAPPED ov) {
    if (track_has(g_cd_handles, h) && g_bad_count > 0) {
        LARGE_INTEGER zero = {0}, pos = {0};
        uint64_t start_off = 0;
        if (ov) {
            start_off = ((uint64_t)ov->OffsetHigh << 32) | ov->Offset;
        } else if (SetFilePointerEx(h, zero, &pos, FILE_CURRENT)) {
            start_off = (uint64_t)pos.QuadPart;
        }
        uint32_t first_sec = (uint32_t)(start_off / SECTOR_SIZE);
        uint32_t last_sec = (uint32_t)((start_off + (n > 0 ? n - 1 : 0)) / SECTOR_SIZE);
        for (uint32_t s = first_sec; s <= last_sec; s++) {
            if (is_bad_sector(s)) {
                log_msg("ReadFile bad sector %u -> ERROR_CRC", s);
                if (out_n) *out_n = 0;
                SetLastError(ERROR_CRC);
                return FALSE;
            }
        }
    }
    return orig_ReadFile(h, buf, n, out_n, ov);
}

static NTSTATUS NTAPI hook_NtDeviceIoControlFile(
    HANDLE h, HANDLE ev, PIO_APC_ROUTINE apc, PVOID apc_ctx, PIO_STATUS_BLOCK iosb,
    ULONG code, PVOID in_buf, ULONG in_len, PVOID out_buf, ULONG out_len
) {
    if (code == IOCTL_SECDRV_MAIN) {
        if (handle_secdrv_ioctl(in_buf, in_len, out_buf, out_len)) {
            iosb->Information = out_len;
            iosb->Status = STATUS_SUCCESS;
        } else {
            iosb->Information = 0;
            iosb->Status = STATUS_UNSUCCESSFUL;
        }
        return iosb->Status;
    }

    if (track_has(g_cd_handles, h)) {
        switch (code) {
            case IOCTL_SCSI_PASS_THROUGH: {
                if (!in_buf || !out_buf || in_len < sizeof(SPT32) || out_len < sizeof(SPT32)) {
                    iosb->Status = STATUS_UNSUCCESSFUL;
                    return iosb->Status;
                }
                if (in_buf != out_buf) memcpy(out_buf, in_buf, in_len < out_len ? in_len : out_len);
                SPT32 *spt = (SPT32 *)out_buf;
                uint8_t *data = (spt->DataBufferOffset && spt->DataBufferOffset < out_len)
                                ? ((uint8_t *)out_buf + spt->DataBufferOffset) : NULL;
                uint32_t room = data ? (out_len - spt->DataBufferOffset) : 0;
                if (room > spt->DataTransferLength) room = spt->DataTransferLength;
                uint32_t written = 0;
                uint8_t sense[3] = {0};
                if (run_scsi(h, spt->Cdb, spt->CdbLength, data, room, &written, sense) == 0) {
                    spt->ScsiStatus = 0;
                    spt->DataTransferLength = written;
                } else {
                    spt->ScsiStatus = 2;
                    spt->DataTransferLength = 0;
                    fill_sense((uint8_t *)out_buf, spt->SenseInfoOffset, spt->SenseInfoLength, sense, out_len);
                }
                iosb->Information = out_len;
                iosb->Status = STATUS_SUCCESS;
                return STATUS_SUCCESS;
            }
            case IOCTL_SCSI_PASS_THROUGH_DIRECT: {
                if (!in_buf || !out_buf || in_len < sizeof(SPTD32) || out_len < sizeof(SPTD32)) {
                    iosb->Status = STATUS_UNSUCCESSFUL;
                    return iosb->Status;
                }
                if (in_buf != out_buf) memcpy(out_buf, in_buf, in_len < out_len ? in_len : out_len);
                SPTD32 *spt = (SPTD32 *)out_buf;
                uint32_t written = 0;
                uint8_t sense[3] = {0};
                if (run_scsi(h, spt->Cdb, spt->CdbLength, (uint8_t *)spt->DataBuffer, spt->DataTransferLength, &written, sense) == 0) {
                    spt->ScsiStatus = 0;
                    spt->DataTransferLength = written;
                } else {
                    spt->ScsiStatus = 2;
                    spt->DataTransferLength = 0;
                    fill_sense((uint8_t *)out_buf, spt->SenseInfoOffset, spt->SenseInfoLength, sense, out_len);
                }
                iosb->Information = out_len;
                iosb->Status = STATUS_SUCCESS;
                return STATUS_SUCCESS;
            }
            case IOCTL_CDROM_RAW_READ: {
                if (!in_buf || !out_buf || in_len < sizeof(RAW_READ_INFO32)) {
                    iosb->Status = STATUS_UNSUCCESSFUL;
                    return iosb->Status;
                }
                RAW_READ_INFO32 *rr = (RAW_READ_INFO32 *)in_buf;
                uint32_t first = (uint32_t)(rr->DiskOffset.QuadPart / SECTOR_SIZE);
                uint32_t count = rr->SectorCount;
                if (count * RAW_SECTOR_SIZE > out_len) count = out_len / RAW_SECTOR_SIZE;
                uint8_t raw[RAW_SECTOR_SIZE];
                for (uint32_t i = 0; i < count; i++) {
                    if (!read_raw_sector(h, first + i, raw)) {
                        log_msg("CDROM_RAW_READ bad sector %u -> STATUS_DEVICE_DATA_ERROR", first + i);
                        iosb->Information = 0;
                        iosb->Status = STATUS_DEVICE_DATA_ERROR;
                        return iosb->Status;
                    }
                    memcpy((uint8_t *)out_buf + i * RAW_SECTOR_SIZE, raw, RAW_SECTOR_SIZE);
                }
                iosb->Information = count * RAW_SECTOR_SIZE;
                iosb->Status = STATUS_SUCCESS;
                return STATUS_SUCCESS;
            }
            case IOCTL_CDROM_READ_TOC: {
                uint8_t toc[20] = { 0, 18, 1, 1, 0, 0x14, 1, 0, 0, 0, 2, 0, 0, 0x14, 0xAA, 0, 0, 0, 0, 0 };
                uint8_t m1[3];
                to_msf(g_total_sectors + LEAD_IN, m1);
                toc[17] = m1[0]; toc[18] = m1[1]; toc[19] = m1[2];
                ULONG n = out_len < 20 ? out_len : 20;
                if (out_buf && n > 0) memcpy(out_buf, toc, n);
                iosb->Information = n;
                iosb->Status = STATUS_SUCCESS;
                return STATUS_SUCCESS;
            }
            case IOCTL_CDROM_CHECK_VERIFY:
            case IOCTL_CDROM_MEDIA_REMOVAL:
            case IOCTL_STORAGE_CHECK_VERIFY:
            case IOCTL_STORAGE_MEDIA_REMOVAL:
            case IOCTL_STORAGE_CHECK_VERIFY2: {
                if (out_buf && out_len >= 4) *(DWORD *)out_buf = 1;
                iosb->Information = out_len >= 4 ? 4 : 0;
                iosb->Status = STATUS_SUCCESS;
                return STATUS_SUCCESS;
            }
            case IOCTL_CDROM_GET_DRIVE_GEOMETRY:
            case IOCTL_DISK_GET_DRIVE_GEOMETRY: {
                if (out_buf && out_len >= 24) {
                    memset(out_buf, 0, 24);
                    *(uint64_t *)out_buf = (uint64_t)g_total_sectors;
                    *(DWORD *)((uint8_t *)out_buf + 8) = 11;  /* RemovableMedia */
                    *(DWORD *)((uint8_t *)out_buf + 12) = 1;  /* TracksPerCylinder */
                    *(DWORD *)((uint8_t *)out_buf + 16) = 1;  /* SectorsPerTrack */
                    *(DWORD *)((uint8_t *)out_buf + 20) = SECTOR_SIZE;
                    iosb->Information = 24;
                    iosb->Status = STATUS_SUCCESS;
                    return STATUS_SUCCESS;
                }
                break;
            }
            case IOCTL_SCSI_GET_ADDRESS: {
                if (out_buf && out_len >= 8) {
                    memset(out_buf, 0, 8);
                    *(DWORD *)out_buf = 8;
                    iosb->Information = 8;
                    iosb->Status = STATUS_SUCCESS;
                    return STATUS_SUCCESS;
                }
                break;
            }
            default:
                log_msg("passthrough CD ioctl=0x%08X", code);
                break;
        }
    }

    return orig_NtDeviceIoControlFile(h, ev, apc, apc_ctx, iosb, code, in_buf, in_len, out_buf, out_len);
}

static void inject_remote_dll(HANDLE hproc, const wchar_t *dll_path) {
    if (!dll_path || !dll_path[0]) return;
    if (GetFileAttributesW(dll_path) == INVALID_FILE_ATTRIBUTES) return;
    SIZE_T bytes = (wcslen(dll_path) + 1) * sizeof(wchar_t);
    void *remote = VirtualAllocEx(hproc, NULL, bytes, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!remote) return;
    if (WriteProcessMemory(hproc, remote, dll_path, bytes, NULL)) {
        FARPROC llw = GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "LoadLibraryW");
        if (llw) {
            HANDLE rt = CreateRemoteThread(hproc, NULL, 0, (LPTHREAD_START_ROUTINE)llw, remote, 0, NULL);
            if (rt) {
                WaitForSingleObject(rt, 5000);
                CloseHandle(rt);
            }
        }
    }
    VirtualFreeEx(hproc, remote, 0, MEM_RELEASE);
}

static void inject_into_child(HANDLE hproc) {
    inject_remote_dll(hproc, g_self_path);
}

static BOOL WINAPI hook_CreateProcessA(
    LPCSTR app, LPSTR cmd, LPSECURITY_ATTRIBUTES pa, LPSECURITY_ATTRIBUTES ta, BOOL inh,
    DWORD flags, LPVOID env, LPCSTR cwd, LPSTARTUPINFOA si, LPPROCESS_INFORMATION pi
) {
    DWORD was_susp = flags & CREATE_SUSPENDED;
    log_msg("CreateProcessA(%s, %s)", app ? app : "", cmd ? cmd : "");
    if (!orig_CreateProcessA(app, cmd, pa, ta, inh, flags | CREATE_SUSPENDED, env, cwd, si, pi))
        return FALSE;
    inject_into_child(pi->hProcess);
    if (!was_susp) ResumeThread(pi->hThread);
    return TRUE;
}

static BOOL WINAPI hook_CreateProcessW(
    LPCWSTR app, LPWSTR cmd, LPSECURITY_ATTRIBUTES pa, LPSECURITY_ATTRIBUTES ta, BOOL inh,
    DWORD flags, LPVOID env, LPCWSTR cwd, LPSTARTUPINFOW si, LPPROCESS_INFORMATION pi
) {
    DWORD was_susp = flags & CREATE_SUSPENDED;
    if (!orig_CreateProcessW(app, cmd, pa, ta, inh, flags | CREATE_SUSPENDED, env, cwd, si, pi))
        return FALSE;
    inject_into_child(pi->hProcess);
    if (!was_susp) ResumeThread(pi->hThread);
    return TRUE;
}

static void init_hooks(void) {
    if (InterlockedCompareExchange(&g_hooks_installed, 1, 0) != 0) return;
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    if (!k32 || !nt) return;

    install_hook(GetProcAddress(k32, "LoadLibraryA"), (void *)hook_LoadLibraryA, (void **)&orig_LoadLibraryA);
    install_hook(GetProcAddress(k32, "LoadLibraryW"), (void *)hook_LoadLibraryW, (void **)&orig_LoadLibraryW);
    install_hook(GetProcAddress(k32, "LoadLibraryExA"), (void *)hook_LoadLibraryExA, (void **)&orig_LoadLibraryExA);
    install_hook(GetProcAddress(k32, "LoadLibraryExW"), (void *)hook_LoadLibraryExW, (void **)&orig_LoadLibraryExW);
    install_hook(GetProcAddress(k32, "CreateFileA"), (void *)hook_CreateFileA, (void **)&orig_CreateFileA);
    install_hook(GetProcAddress(k32, "CreateFileW"), (void *)hook_CreateFileW, (void **)&orig_CreateFileW);
    install_hook(GetProcAddress(k32, "CloseHandle"), (void *)hook_CloseHandle, (void **)&orig_CloseHandle);
    install_hook(GetProcAddress(k32, "ReadFile"), (void *)hook_ReadFile, (void **)&orig_ReadFile);
    install_hook(GetProcAddress(k32, "CreateProcessA"), (void *)hook_CreateProcessA, (void **)&orig_CreateProcessA);
    install_hook(GetProcAddress(k32, "CreateProcessW"), (void *)hook_CreateProcessW, (void **)&orig_CreateProcessW);
    install_hook(GetProcAddress(nt, "NtDeviceIoControlFile"), (void *)hook_NtDeviceIoControlFile, (void **)&orig_NtDeviceIoControlFile);
    log_msg("[pid=%lu] hooks initialized (LoadLibA=%p CreateFileA=%p NtDevIo=%p)",
            GetCurrentProcessId(), orig_LoadLibraryA, orig_CreateFileA, orig_NtDeviceIoControlFile);
}

__declspec(dllexport) int __cdecl Setup(LPCSTR subkey, char *fullpath) {
    (void)subkey;
    (void)fullpath;
    log_msg("drvmgt::Setup called -> returning 100");
    init_hooks();
    return 100;
}

__declspec(dllexport) int __cdecl Remove(LPCSTR subkey) {
    (void)subkey;
    log_msg("drvmgt::Remove called -> returning 100");
    return 100;
}

BOOL WINAPI DllMain(HINSTANCE hinst, DWORD reason, LPVOID reserved) {
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        g_self = hinst;
        DisableThreadLibraryCalls(hinst);
        InitializeCriticalSection(&g_lock);
        GetModuleFileNameW(hinst, g_self_path, MAX_PATH);
        load_config();
        init_hooks();
    }
    return TRUE;
}
