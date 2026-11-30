#include <windows.h>
#include <winrt/base.h>
#include <cstdio>
#include <string>

// Keep the hosted runner's profile and logon session while exercising ordinary-user setup.
int wmain(int argc, wchar_t** argv) {
    if (argc != 3) return ERROR_INVALID_PARAMETER;
    try {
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
        if (elevation.TokenIsElevated) throw winrt::hresult_error(E_ACCESSDENIED, L"Setup test token is still elevated.");

        std::wstring command = std::wstring(L"\"") + argv[1] + L"\" " + argv[2];
        STARTUPINFOW startup{sizeof(startup)};
        PROCESS_INFORMATION child{};
        winrt::check_bool(CreateProcessAsUserW(user_token.get(), argv[1], command.data(), nullptr, nullptr,
            FALSE, CREATE_NO_WINDOW, nullptr, nullptr, &startup, &child));
        winrt::handle process(child.hProcess), thread(child.hThread);
        auto wait = WaitForSingleObject(process.get(), 180000);
        if (wait == WAIT_TIMEOUT) {
            winrt::check_bool(TerminateProcess(process.get(), ERROR_TIMEOUT));
            throw winrt::hresult_error(HRESULT_FROM_WIN32(ERROR_TIMEOUT), L"Setup test timed out.");
        }
        winrt::check_bool(wait == WAIT_OBJECT_0);
        DWORD code{};
        winrt::check_bool(GetExitCodeProcess(process.get(), &code));
        return static_cast<int>(code);
    } catch (winrt::hresult_error const& error) {
        std::fwprintf(stderr, L"Cannot run ordinary-user setup (0x%08X): %ls\n",
            static_cast<unsigned>(error.code()), error.message().c_str());
        return 1;
    }
}
