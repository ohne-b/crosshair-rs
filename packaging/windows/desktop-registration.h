#pragma once
#include <windows.h>

// Existing machine-wide installs take precedence. Read the current user's record only if there is no machine key.
inline LSTATUS read_desktop_registration(PCWSTR key, PCWSTR name, PWSTR value, DWORD& bytes, HKEY* source = nullptr) {
    if (source) *source = nullptr;
    HKEY registration{};
    constexpr REGSAM access = KEY_QUERY_VALUE | KEY_WOW64_64KEY;
    HKEY hive = HKEY_LOCAL_MACHINE;
    auto status = RegOpenKeyExW(hive, key, 0, access, &registration);
    if (status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND) {
        hive = HKEY_CURRENT_USER;
        status = RegOpenKeyExW(hive, key, 0, access, &registration);
    }
    if (status != ERROR_SUCCESS) return status;
    if (source) *source = hive;
    status = RegGetValueW(registration, nullptr, name, RRF_RT_REG_SZ, nullptr, value, &bytes);
    RegCloseKey(registration);
    return status;
}
