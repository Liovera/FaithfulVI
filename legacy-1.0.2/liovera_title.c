// liovera_title.dll: VODKA mod (VODKA loads it from the mods folder beside vodka.exe; PlayGTAVI's script puts it there).
// Subclasses the game window inside vodka.exe so every title change becomes "Grand Theft Auto VI" before Windows
// applies it: no flicker, unlike resetting the title from outside. Also sets the VI logo, which is built into
// this DLL (liovera_title.rc) so it works wherever VODKA keeps its mods.
// Built by build.ps1 with MSVC.
#include <windows.h>

static const wchar_t TITLE[] = L"Grand Theft Auto VI";
static WNDPROC orig;
static HINSTANCE self;
static HICON iconBig, iconSmall;

static LRESULT CALLBACK Proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_SETTEXT) l = (LPARAM)TITLE;  // VODKA writes "Americas | larp 30 fps ..." here
    if (m == WM_SETICON && iconBig) l = (LPARAM)(w == ICON_BIG ? iconBig : iconSmall);  // keep our logo if anything resets it
    return CallWindowProcW(orig, h, m, w, l);
}

static BOOL CALLBACK FindGameWindow(HWND h, LPARAM out)
{
    DWORD pid; wchar_t cls[64];
    GetWindowThreadProcessId(h, &pid);
    if (pid == GetCurrentProcessId() && GetClassNameW(h, cls, 64) && !lstrcmpW(cls, L"sgaWindowClass")) {
        *(HWND *)out = h;
        return FALSE;
    }
    return TRUE;
}

static DWORD WINAPI Run(LPVOID unused)
{
    iconBig = LoadImageW(self, MAKEINTRESOURCEW(1), IMAGE_ICON, GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON), 0);
    iconSmall = LoadImageW(self, MAKEINTRESOURCEW(1), IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), 0);
    HWND h = NULL;
    // Mods load before the game makes its window: wait for it
    for (;;) {
        EnumWindows(FindGameWindow, (LPARAM)&h);
        if (h) break;
        Sleep(100);
    }
    orig = (WNDPROC)SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)Proc);
    SetWindowTextW(h, TITLE);
    if (iconBig) {
        SendMessageW(h, WM_SETICON, ICON_BIG, (LPARAM)iconBig);
        SendMessageW(h, WM_SETICON, ICON_SMALL, (LPARAM)iconSmall);
    }
    return 0;
}

BOOL WINAPI DllMain(HINSTANCE inst, DWORD reason, LPVOID reserved)
{
    if (reason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(inst);
        self = inst;
        HANDLE t = CreateThread(NULL, 0, Run, NULL, 0, NULL);
        if (t) CloseHandle(t);
    }
    return TRUE;
}
