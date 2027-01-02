/*
 * mrplayer_cd32_run.exe — tiny 32-bit GUI-subsystem launcher (no console flash) that spawns
 * a 32-bit SafeDisc game suspended, injects `mrplayer_cd32.dll` before the entrypoint executes,
 * resumes the game, and waits for it.
 */
#define _CRT_SECURE_NO_WARNINGS
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <shellapi.h>
#include <stdio.h>

#pragma comment(lib, "shell32.lib")

static void inject_dll(HANDLE hproc, const wchar_t *path) {
    if (!path || !path[0]) return;
    if (GetFileAttributesW(path) == INVALID_FILE_ATTRIBUTES) return;
    SIZE_T bytes = (wcslen(path) + 1) * sizeof(wchar_t);
    void *remote = VirtualAllocEx(hproc, NULL, bytes, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!remote) return;
    if (WriteProcessMemory(hproc, remote, path, bytes, NULL)) {
        FARPROC llw = GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "LoadLibraryW");
        if (llw) {
            HANDLE rt = CreateRemoteThread(hproc, NULL, 0, (LPTHREAD_START_ROUTINE)llw, remote, 0, NULL);
            if (rt) {
                WaitForSingleObject(rt, 10000);
                CloseHandle(rt);
            }
        }
    }
    VirtualFreeEx(hproc, remote, 0, MEM_RELEASE);
}

int WINAPI wWinMain(HINSTANCE hInst, HINSTANCE hPrev, LPWSTR lpCmdLine, int nShowCmd) {
    (void)hInst;
    (void)hPrev;
    (void)lpCmdLine;
    (void)nShowCmd;

    int argc = 0;
    LPWSTR *argv = CommandLineToArgvW(GetCommandLineW(), &argc);
    if (!argv || argc < 3) {
        if (argv) LocalFree(argv);
        return 2;
    }

    const wchar_t *dll_path = argv[1];
    const wchar_t *exe_path = argv[2];

    wchar_t cmdline[8192];
    size_t pos = 0;
    pos += (size_t)_snwprintf(cmdline + pos, 8192 - pos, L"\"%s\"", exe_path);
    for (int i = 3; i < argc && pos < 8000; i++) {
        pos += (size_t)_snwprintf(cmdline + pos, 8192 - pos, L" \"%s\"", argv[i]);
    }

    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    ZeroMemory(&si, sizeof(si));
    ZeroMemory(&pi, sizeof(pi));
    si.cb = sizeof(si);

    if (!CreateProcessW(exe_path, cmdline, NULL, NULL, FALSE, CREATE_SUSPENDED, NULL, NULL, &si, &pi)) {
        DWORD err = GetLastError();
        LocalFree(argv);
        return (int)(err ? err : 1);
    }

    inject_dll(pi.hProcess, dll_path);

    ResumeThread(pi.hThread);
    WaitForSingleObject(pi.hProcess, INFINITE);
    DWORD code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    LocalFree(argv);
    return (int)code;
}
