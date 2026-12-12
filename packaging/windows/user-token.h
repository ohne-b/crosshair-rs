#pragma once
#include <windows.h>
#include <winrt/base.h>

// Keep the current profile and logon session while dropping administrator privileges.
inline winrt::handle desktop_user_token() {
    winrt::handle process_token, user_token;
    constexpr DWORD access = TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT | TOKEN_ASSIGN_PRIMARY;
    winrt::check_bool(OpenProcessToken(GetCurrentProcess(), access, process_token.put()));
    winrt::check_bool(CreateRestrictedToken(process_token.get(), LUA_TOKEN | DISABLE_MAX_PRIVILEGE,
        0, nullptr, 0, nullptr, 0, nullptr, user_token.put()));

    alignas(DWORD) BYTE sid[SECURITY_MAX_SID_SIZE]{};
    DWORD size = sizeof(sid);
    winrt::check_bool(CreateWellKnownSid(WinMediumLabelSid, nullptr, sid, &size));
    TOKEN_MANDATORY_LABEL label{{sid, SE_GROUP_INTEGRITY}};
    winrt::check_bool(SetTokenInformation(user_token.get(), TokenIntegrityLevel, &label, sizeof(label) + size));
    TOKEN_ELEVATION elevation{};
    winrt::check_bool(GetTokenInformation(user_token.get(), TokenElevation, &elevation, sizeof(elevation), &size));
    if (elevation.TokenIsElevated) throw winrt::hresult_error(E_ACCESSDENIED, L"Setup token is still elevated.");
    return user_token;
}
