#include <windows.h>
#include "desktop-registration.h"
#include <aclapi.h>
#include <sddl.h>
#include <shellapi.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <propkey.h>
#include <msi.h>
#include <msiquery.h>
#include <restartmanager.h>
#include <bcrypt.h>
#include <winrt/Windows.ApplicationModel.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Management.Deployment.h>
#include "user-token.h"
#include <thread>
#include <array>
#include <filesystem>
#include <string>
#include <vector>

namespace fs = std::filesystem;
using namespace winrt;
using namespace Windows::Management::Deployment;

#ifdef PREVIEW_CHANNEL
constexpr auto channel = L"crosshair-rs.Preview";
constexpr auto product = L"crosshair-rs Preview";
constexpr auto store_name = L"Desktop.Preview";
constexpr auto legacy_family = L"OhneB.crosshair-rs.Preview_0c0cqzve6jhp6";
constexpr auto widget_family = L"OhneB.crosshair-rs.GameBar.Preview_0c0cqzve6jhp6";
#else
constexpr auto channel = L"crosshair-rs";
constexpr auto product = L"crosshair-rs";
constexpr auto store_name = L"Desktop";
constexpr auto legacy_family = L"OhneB.crosshair-rs_0c0cqzve6jhp6";
constexpr auto widget_family = L"OhneB.crosshair-rs.GameBar_0c0cqzve6jhp6";
#endif

constexpr auto run_key = L"Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const std::wstring arp_key = std::wstring(L"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\") + channel;
const std::wstring pending_key = std::wstring(L"Software\\ohne-b\\") + channel + L"\\Uninstall";

void fail(wchar_t const* message) { throw hresult_error(E_FAIL, message); }

std::wstring registry_string(HKEY hive, std::wstring const& key, std::wstring const& name) {
    DWORD length{};
    auto status = RegGetValueW(hive, key.c_str(), name.c_str(), RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
                                nullptr, nullptr, &length);
    if (status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND) return {};
    check_win32(status);
    if (length < sizeof(wchar_t) || length > 65536) fail(L"Invalid Windows registration.");
    std::vector<wchar_t> text(length / sizeof(wchar_t));
    check_win32(RegGetValueW(hive, key.c_str(), name.c_str(), RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
                             nullptr, text.data(), &length));
    return text.data();
}

fs::path known_folder(REFKNOWNFOLDERID id) {
    PWSTR raw{};
    check_hresult(SHGetKnownFolderPath(id, 0, nullptr, &raw));
    fs::path result(raw);
    CoTaskMemFree(raw);
    return result;
}

DWORD attributes(fs::path const& path) {
    auto value = GetFileAttributesW(path.c_str());
    if (value == INVALID_FILE_ATTRIBUTES) {
        auto error = GetLastError();
        if (error != ERROR_FILE_NOT_FOUND && error != ERROR_PATH_NOT_FOUND) check_win32(error);
    }
    return value;
}

handle open_file(fs::path const& path, DWORD access, DWORD share, DWORD creation = OPEN_EXISTING) {
    auto raw = CreateFileW(path.c_str(), access, share, nullptr, creation,
                           FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS, nullptr);
    if (raw == INVALID_HANDLE_VALUE) throw_last_error();
    handle file(raw);
    BY_HANDLE_FILE_INFORMATION info{};
    check_bool(GetFileInformationByHandle(file.get(), &info));
    if (info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) fail(L"Setup cannot follow a linked file or folder.");
    return file;
}

// Keep directories in the selected path in place during user-data operations.
std::vector<handle> lock_parents(fs::path path) {
    std::vector<handle> locks;
    while (path.has_relative_path()) {
        locks.emplace_back(open_file(path, FILE_READ_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE));
        path = path.parent_path();
    }
    return locks;
}

std::wstring digest(HANDLE file) {
    LARGE_INTEGER zero{};
    check_bool(SetFilePointerEx(file, zero, nullptr, FILE_BEGIN));
    struct Hash {
        BCRYPT_HASH_HANDLE value{};
        ~Hash() { if (value) BCryptDestroyHash(value); }
    } hash;
    check_nt(BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &hash.value, nullptr, 0, nullptr, 0, 0));
    std::array<BYTE, 65536> buffer{};
    DWORD count{};
    do {
        check_bool(ReadFile(file, buffer.data(), static_cast<DWORD>(buffer.size()), &count, nullptr));
        check_nt(BCryptHashData(hash.value, buffer.data(), count, 0));
    } while (count);
    std::array<BYTE, 32> bytes{};
    check_nt(BCryptFinishHash(hash.value, bytes.data(), static_cast<ULONG>(bytes.size()), 0));
    std::wstring result;
    for (auto b : bytes) {
        result += L"0123456789abcdef"[b >> 4];
        result += L"0123456789abcdef"[b & 15];
    }
    return result;
}

void erase_tree(fs::path const& path) {
    auto attr = attributes(path);
    if (attr == INVALID_FILE_ATTRIBUTES) return;
    if ((attr & FILE_ATTRIBUTE_DIRECTORY) && !(attr & FILE_ATTRIBUTE_REPARSE_POINT)) {
        auto lock = open_file(path, FILE_READ_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE);
        for (auto const& entry : fs::directory_iterator(path)) erase_tree(entry.path());
    }
    // Delete the entry itself. Clearing read-only by path could change an external hardlink.
    auto raw = CreateFileW(path.c_str(), DELETE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                           nullptr, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, nullptr);
    if (raw == INVALID_HANDLE_VALUE) throw_last_error();
    handle entry(raw);
    FILE_DISPOSITION_INFO_EX flags{FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE};
    check_bool(SetFileInformationByHandle(entry.get(), FileDispositionInfoEx, &flags, sizeof(flags)));
}

fs::path data_directory() { return known_folder(FOLDERID_LocalAppData) / L"crosshair-rs" / store_name; }

handle lock_store(fs::path const& directory) {
    if (attributes(directory) == INVALID_FILE_ATTRIBUTES) return {};
    try {
        return open_file(directory / L"state.lock", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_DELETE, OPEN_ALWAYS);
    } catch (hresult_error const& error) {
        if (error.code() == HRESULT_FROM_WIN32(ERROR_SHARING_VIOLATION))
            fail(L"Save your edits and choose Quit from the crosshair-rs tray menu, then try again.");
        throw;
    }
}

void remove_package(PackageManager const& manager, Windows::ApplicationModel::Package const& package) {
    auto operation = manager.RemovePackageAsync(package.Id().FullName());
    auto result = operation.get();
    if (FAILED(result.ExtendedErrorCode())) throw hresult_error(result.ExtendedErrorCode(), result.ErrorText());
}

void copy_tree(fs::path const& source, fs::path const& target, bool check_only) {
    auto attr = attributes(source);
    auto input = open_file(source, GENERIC_READ, FILE_SHARE_READ);
    if (attr & FILE_ATTRIBUTE_DIRECTORY) {
        if (!check_only) check_bool(CreateDirectoryW(target.c_str(), nullptr));
        auto output = open_file(target, FILE_READ_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE);
        for (auto const& entry : fs::directory_iterator(source))
            copy_tree(entry.path(), target / entry.path().filename(), check_only);
    } else {
        if (!check_only) check_bool(CopyFileW(source.c_str(), target.c_str(), TRUE));
        auto output = open_file(target, GENERIC_READ, FILE_SHARE_READ);
        if (digest(input.get()) != digest(output.get()))
            fail(L"Your desktop and previous installation have different saved data. Both copies have been kept.");
    }
}

bool transient(fs::path const& name) {
    return name == L"state.lock" || name == L"updates" || name == L"staging" || name == L"Shell" ||
           name.wstring().starts_with(L"startup-");
}

handle migrate_data(fs::path const& source, fs::path const& target) {
    if (attributes(source) == INVALID_FILE_ATTRIBUTES) return {};
    auto parents = lock_parents(source);
    auto old_store = lock_store(source);
    // A killed copy is retried in this package's own transient storage under the same store lock.
    auto staging = source / L"staging";
    fs::create_directory(staging);
    auto staging_lock = open_file(staging, FILE_READ_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE);
    auto stage = staging / L"desktop-migration";
    erase_tree(stage);
    auto target_parents = lock_parents(target.parent_path().parent_path());
    fs::create_directory(target.parent_path());
    auto parent = open_file(target.parent_path(), FILE_READ_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE);
    auto exists = attributes(target) != INVALID_FILE_ATTRIBUTES;
    if (exists) {
        auto folder = open_file(target, FILE_READ_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE);
        if (fs::is_empty(target)) {
            folder.close();
            check_bool(RemoveDirectoryW(target.c_str()));
            exists = false;
        }
    }
    auto destination = exists ? target : stage;
    if (!exists) {
        // NTFS preserves permissions on rename. Start with a fresh desktop directory
        // so every copied child inherits this user's desktop ACL, not the package ACL.
        check_bool(CreateDirectoryW(target.c_str(), nullptr));
        check_bool(MoveFileExW(target.c_str(), stage.c_str(), MOVEFILE_WRITE_THROUGH));
    }
    try {
        auto output = open_file(destination, FILE_READ_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE);
        auto active = exists ? lock_store(destination) : handle{};
        for (auto const& entry : fs::directory_iterator(source)) {
            auto name = entry.path().filename();
            if (!transient(name)) copy_tree(entry.path(), destination / name, exists);
        }
        output.close();
        if (!exists) check_bool(MoveFileExW(stage.c_str(), target.c_str(), MOVEFILE_WRITE_THROUGH));
    } catch (...) {
        if (!exists) erase_tree(stage);
        throw;
    }
    return old_store;
}

void set_startup(fs::path const&, bool);
void set_shortcut(fs::path const&, bool, bool = false, fs::path const& previous = {});

fs::path clean_path(fs::path path);

struct Installation {
    HKEY hive;
    fs::path path;
};

Installation installation() {
    HKEY hive{};
    std::array<wchar_t, 32768> location{};
    DWORD bytes = sizeof(location);
    auto result = read_desktop_registration(arp_key.c_str(), L"InstallLocation", location.data(), bytes, &hive);
    if (!hive && (result == ERROR_FILE_NOT_FOUND || result == ERROR_PATH_NOT_FOUND)) return {HKEY_CURRENT_USER, {}};
    check_win32(result);
    if (!location.front()) fail(L"The registered desktop installation has no install location.");
    return {hive, clean_path(location.data())};
}

// Personal setup normally runs asInvoker. If explicitly elevated, run the same
// command once with a restricted token, preserving /D, silent mode and exit status.
bool needs_user_token(TOKEN_ELEVATION_TYPE kind, DWORD session) {
    if (!session) fail(L"Run personal setup from a Windows desktop session.");
    return kind == TokenElevationTypeFull;
}

int personal_setup() {
    TOKEN_ELEVATION_TYPE kind{};
    DWORD size{}, session{};
    TOKEN_ELEVATION elevation{};
    check_bool(GetTokenInformation(GetCurrentProcessToken(), TokenElevation, &elevation, sizeof(elevation), &size));
    if (!elevation.TokenIsElevated) return -1;
    check_bool(GetTokenInformation(GetCurrentProcessToken(), TokenElevationType, &kind, sizeof(kind), &size));
    check_bool(ProcessIdToSessionId(GetCurrentProcessId(), &session));
    if (!needs_user_token(kind, session)) return -1;
    auto token = desktop_user_token();
    std::wstring image(32768, 0), command(GetCommandLineW());
    auto length = GetModuleFileNameW(nullptr, image.data(), static_cast<DWORD>(image.size()));
    if (!length || length == image.size()) throw_last_error();
    STARTUPINFOW startup{sizeof(startup)};
    PROCESS_INFORMATION child{};
    check_bool(CreateProcessAsUserW(token.get(), image.c_str(), command.data(), nullptr, nullptr,
        FALSE, 0, nullptr, nullptr, &startup, &child));
    handle process(child.hProcess), thread(child.hThread);
    check_bool(WaitForSingleObject(process.get(), INFINITE) == WAIT_OBJECT_0);
    DWORD code{};
    check_bool(GetExitCodeProcess(process.get(), &code));
    return static_cast<int>(code);
}

bool legacy_startup() {
    auto key = std::wstring(L"Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\SystemAppData\\") +
               legacy_family + L"\\CrosshairEngineStartup";
    DWORD value{}, bytes = sizeof(value);
    auto status = RegGetValueW(HKEY_CURRENT_USER, key.c_str(), L"State", RRF_RT_REG_DWORD, nullptr, &value, &bytes);
    if (status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND) return false;
    check_win32(status);
    using State = Windows::ApplicationModel::StartupTaskState;
    return value == static_cast<DWORD>(State::Enabled) || value == static_cast<DWORD>(State::EnabledByPolicy);
}

void migrate_legacy(Installation const& desktop) {
    PackageManager manager;
    for (auto const& package : manager.FindPackagesForUser(L"", legacy_family)) {
        const auto version = package.Id().Version();
        wchar_t order[32]{};
        swprintf_s(order, L"v%05u.%05u.%05u.%05u", version.Major, version.Minor, version.Build, version.Revision);
        if (registry_string(desktop.hive, arp_key, L"VersionOrder") < order)
            fail(L"The packaged app is newer than this desktop installer. Download a newer release to migrate it.");
        auto source = known_folder(FOLDERID_LocalAppData) / L"Packages" / legacy_family / L"LocalState";
        auto lock = migrate_data(source, data_directory());
        if (legacy_startup()) set_startup(desktop.path, true);
        set_shortcut(desktop.path, true, true);
        remove_package(manager, package);
        break;
    }
}

fs::path clean_path(fs::path path) {
    if (path.empty()) return {};
    if (!path.is_absolute() || path.root_name().wstring().size() != 2 ||
        path.wstring().find_first_of(L"\"*?") != std::wstring::npos ||
        path.wstring().find(L':', 2) != std::wstring::npos)
        fail(L"Choose a folder on a local drive.");
    for (auto const& part : path.relative_path()) {
        auto name = part.wstring();
        if (!name.empty() && (name.back() == L'.' || name.back() == L' '))
            fail(L"Choose a folder without trailing spaces or dots.");
    }
    while (path != path.root_path() && path.filename().empty()) path = path.parent_path();
    if (path == path.root_path() || GetDriveTypeW(path.root_path().c_str()) != DRIVE_FIXED)
        fail(L"Choose a dedicated folder on a local drive.");
    return path;
}

bool administrator_sid(PSID sid) {
    if (IsWellKnownSid(sid, WinBuiltinAdministratorsSid) || IsWellKnownSid(sid, WinLocalSystemSid)) return true;
    PSID service{};
    check_bool(ConvertStringSidToSidW(L"S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464", &service));
    auto trusted_installer = EqualSid(sid, service);
    LocalFree(service);
    return trusted_installer != FALSE;
}

void require_protected_directory(HANDLE directory, bool children, PSID user) {
    PSID owner{};
    PACL acl{};
    PSECURITY_DESCRIPTOR raw{};
    check_win32(GetSecurityInfo(directory, SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                                &owner, nullptr, &acl, nullptr, &raw));
    struct Descriptor { PSECURITY_DESCRIPTOR value; ~Descriptor() { LocalFree(value); } } descriptor{raw};
    auto writable = DELETE | WRITE_DAC | WRITE_OWNER | FILE_DELETE_CHILD | GENERIC_ALL | GENERIC_WRITE;
    if (children) writable |= FILE_ADD_SUBDIRECTORY | FILE_ADD_FILE | FILE_WRITE_ATTRIBUTES;
    auto trusted = [user](PSID sid) { return (user && EqualSid(user, sid)) || administrator_sid(sid); };
    bool safe = acl && trusted(owner);
    for (WORD i = 0; safe && i < acl->AceCount; ++i) {
        void* value{};
        check_bool(GetAce(acl, i, &value));
        auto ace = static_cast<ACCESS_ALLOWED_ACE*>(value);
        const bool inherit_only = (ace->Header.AceFlags & INHERIT_ONLY_ACE) != 0;
        if (inherit_only && (!user || !children)) continue;
        if (ace->Header.AceType == ACCESS_ALLOWED_ACE_TYPE)
            safe = !(ace->Mask & writable) || trusted(&ace->SidStart) ||
                   (inherit_only && IsWellKnownSid(&ace->SidStart, WinCreatorOwnerSid));
        else if (ace->Header.AceType != ACCESS_DENIED_ACE_TYPE) safe = false;
    }
    if (!safe) fail(L"Choose a private folder. Other Windows users must not be able to replace the installed app.");
}

std::vector<handle> protect_install_path(fs::path const& target, bool per_user) {
    alignas(TOKEN_USER) std::array<BYTE, sizeof(TOKEN_USER) + SECURITY_MAX_SID_SIZE> token{};
    PSID user{};
    if (per_user) {
        DWORD size{};
        check_bool(GetTokenInformation(GetCurrentProcessToken(), TokenUser, token.data(), static_cast<DWORD>(token.size()), &size));
        user = reinterpret_cast<TOKEN_USER*>(token.data())->User.Sid;
    }
    auto parent = target.parent_path();
    while (attributes(parent) == INVALID_FILE_ATTRIBUTES) parent = parent.parent_path();
    const auto target_attributes = attributes(target);
    const bool exists = target_attributes != INVALID_FILE_ATTRIBUTES;
    if (!(attributes(parent) & FILE_ATTRIBUTE_DIRECTORY) || (exists && !(target_attributes & FILE_ATTRIBUTE_DIRECTORY)))
        fail(L"Choose a folder for the application.");
    std::vector<handle> locks;
    for (auto path = parent;; path = path.parent_path()) {
        DWORD access = READ_CONTROL | FILE_READ_ATTRIBUTES;
        if (per_user && !exists && path == parent) access |= FILE_ADD_SUBDIRECTORY;
        locks.emplace_back(open_file(path, access, FILE_SHARE_READ | FILE_SHARE_WRITE));
        require_protected_directory(locks.back().get(), path == parent, user);
        if (path == path.root_path()) break;
    }
    if (exists) {
        DWORD access = READ_CONTROL | FILE_READ_ATTRIBUTES;
        if (per_user) access |= FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY;
        auto current = open_file(target, access, FILE_SHARE_READ | FILE_SHARE_WRITE);
        require_protected_directory(current.get(), true, user);
    }
    return locks;
}

bool overlapping_paths(fs::path const& first, fs::path const& second) {
    auto a = fs::weakly_canonical(first), b = fs::weakly_canonical(second);
    auto i = a.begin(), j = b.begin();
    while (i != a.end() && j != b.end()) {
        if (_wcsicmp(i->c_str(), j->c_str()) != 0) return false;
        ++i;
        ++j;
    }
    return true;
}

void check_closed(fs::path const& installed) {
    if (installed.empty()) return;
    struct Session {
        DWORD id{};
        ~Session() { RmEndSession(id); }
    } session;
    wchar_t key[CCH_RM_SESSION_KEY + 1]{};
    check_win32(RmStartSession(&session.id, 0, key));
    auto editor = installed / L"crosshair-editor.exe";
    auto engine = installed / L"crosshair-engine.exe";
    LPCWSTR files[]{editor.c_str(), engine.c_str()};
    check_win32(RmRegisterResources(session.id, 2, files, 0, nullptr, 0, nullptr));
    UINT needed{}, count{};
    DWORD reasons{};
    auto status = RmGetList(session.id, &needed, &count, nullptr, &reasons);
    if (status == ERROR_MORE_DATA || needed) fail(L"Save your edits and choose Quit from the crosshair-rs tray menu, then try again.");
    check_win32(status);
}

fs::path shortcut_path() {
    return known_folder(FOLDERID_Desktop) / (std::wstring(product) + L".lnk");
}

enum class Shortcut { absent, other, desktop, legacy };

Shortcut find_shortcut(fs::path const& path, fs::path const& installed) {
    auto attr = attributes(path);
    if (attr == INVALID_FILE_ATTRIBUTES) return Shortcut::absent;
    if (attr & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)) return Shortcut::other;
    auto file = open_file(path, GENERIC_READ, FILE_SHARE_READ);
    auto link = create_instance<IShellLinkW>(CLSID_ShellLink);
    if (FAILED(link.as<IPersistFile>()->Load(path.c_str(), STGM_READ))) return Shortcut::other;
    std::array<wchar_t,32768> current{};
    check_hresult(link->GetPath(current.data(), static_cast<int>(current.size()), nullptr, SLGP_RAWPATH));
    if (!installed.empty() && _wcsicmp(current.data(), (installed / L"crosshair-editor.exe").c_str()) == 0)
        return Shortcut::desktop;
    PROPVARIANT identity{};
    auto legacy = SUCCEEDED(link.as<IPropertyStore>()->GetValue(PKEY_AppUserModel_ID, &identity)) &&
                  identity.vt == VT_LPWSTR && identity.pwszVal && std::wstring(legacy_family) + L"!Editor" == identity.pwszVal;
    PropVariantClear(&identity);
    return legacy ? Shortcut::legacy : Shortcut::other;
}

void write_shortcut(fs::path const& path, fs::path const& installed) {
    auto target = installed / L"crosshair-editor.exe";
    auto link = create_instance<IShellLinkW>(CLSID_ShellLink);
    check_hresult(link->SetPath(target.c_str()));
    // A 64-bit shell can otherwise save Program Files as a known-folder ID
    // that the 32-bit installer resolves to Program Files (x86) on removal.
    auto data = link.as<IShellLinkDataList>();
    DWORD flags{};
    check_hresult(data->GetFlags(&flags));
    check_hresult(data->SetFlags(flags | SLDF_DISABLE_KNOWNFOLDER_RELATIVE_TRACKING));
    check_hresult(link->SetWorkingDirectory(installed.c_str()));
    check_hresult(link->SetIconLocation(target.c_str(), 0));
    check_hresult(link.as<IPersistFile>()->Save(path.c_str(), TRUE));
}

void set_shortcut(fs::path const& installed, bool enabled, bool existing_only, fs::path const& previous) {
    auto path = shortcut_path();
    auto shortcut = find_shortcut(path, previous.empty() ? installed : previous);
    if (shortcut == Shortcut::other) {
        if (enabled && !existing_only) fail(L"A different desktop item already uses this name.");
        return;
    }
    if (shortcut == Shortcut::absent && (!enabled || existing_only)) return;
    if (shortcut == Shortcut::desktop && enabled && previous.empty()) return;
    if (!enabled) { check_bool(DeleteFileW(path.c_str())); return; }
    write_shortcut(path, installed);
}

std::wstring startup_command(fs::path const& installed) {
    return L"\"" + (installed / L"crosshair-engine.exe").wstring() + L"\" --startup";
}

void set_startup(fs::path const& installed, bool enabled) {
    auto value = startup_command(installed);
    auto current = registry_string(HKEY_CURRENT_USER, run_key, channel);
    if (!current.empty() && current != value) {
        if (enabled) fail(L"Another startup command already uses this name.");
        return;
    }
    if (enabled) check_win32(RegSetKeyValueW(HKEY_CURRENT_USER, run_key, channel, REG_SZ,
                              value.c_str(), static_cast<DWORD>((value.size()+1)*sizeof(wchar_t))));
    else if (!current.empty()) check_win32(RegDeleteKeyValueW(HKEY_CURRENT_USER, run_key, channel));
}

void require_startup_approval(DWORD state, DWORD size) {
    if (size >= sizeof(DWORD)) {
        if (state == 2 || state == 6) return;
        if (state == 3 || state == 7) fail(L"Enable crosshair-rs in Windows Settings > Apps > Startup.");
    }
    fail(L"Unrecognized Windows startup setting.");
}

bool startup_enabled() {
    DWORD record[3]{}, size = sizeof(record);
    auto status = RegGetValueW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run",
                               channel, RRF_RT_REG_BINARY | RRF_SUBKEY_WOW6464KEY, nullptr, record, &size);
    if (status != ERROR_FILE_NOT_FOUND && status != ERROR_PATH_NOT_FOUND) {
        check_win32(status);
        require_startup_approval(record[0], size);
    }
    auto command = registry_string(HKEY_CURRENT_USER, run_key, channel);
    if (command.empty()) return legacy_startup();
    auto installed = installation().path;
    auto expected = startup_command(installed);
    if (installed.empty() || _wcsicmp(command.c_str(), expected.c_str()) != 0)
        fail(L"A different startup command already uses this name.");
    return true;
}

DWORD run_setup_child(fs::path const& program, std::wstring const& options, DWORD timeout = INFINITE) {
    auto arguments = L"\"" + program.wstring() + L"\" " + options;
    STARTUPINFOW start{sizeof(start)};
    PROCESS_INFORMATION process{};
    check_bool(CreateProcessW(program.c_str(), arguments.data(), nullptr, nullptr, FALSE, CREATE_NO_WINDOW,
                              nullptr, nullptr, &start, &process));
    handle child(process.hProcess), thread(process.hThread);
    auto wait = WaitForSingleObject(child.get(), timeout);
    if (wait == WAIT_TIMEOUT) return ERROR_TIMEOUT;
    if (wait != WAIT_OBJECT_0) throw_last_error();
    DWORD result{};
    check_bool(GetExitCodeProcess(child.get(), &result));
    return result;
}

void configure_startup(fs::path const& installed, bool enabled) {
    auto result = run_setup_child(installed / L"crosshair-engine.exe",
                                   enabled ? L"--configure-startup true" : L"--configure-startup false", 30000);
    if (result) fail(L"Windows could not change launch at sign-in. Check Settings and Windows Startup apps.");
}

bool has_gamebar() {
    return PackageManager().FindPackagesForUser(L"", widget_family).First().HasCurrent();
}

void remove_gamebar() {
    PackageManager manager;
    for (auto const& package : manager.FindPackagesForUser(L"", widget_family)) {
        remove_package(manager, package);
        break;
    }
}

std::wstring gamebar_install_error(HRESULT error) {
    if (error == HRESULT_FROM_WIN32(ERROR_CANCELLED) || error == HRESULT_FROM_WIN32(ERROR_INSTALL_USEREXIT))
        return L"Game Bar setup was canceled. Retry to install the widget, or clear Xbox Game Bar widget to install the desktop app only.";
    if (error == E_ACCESSDENIED)
        return L"The widget requires administrator approval from the same Windows account. To install the desktop app only, clear Xbox Game Bar widget.";
    if (error == HRESULT_FROM_WIN32(ERROR_PACKAGES_IN_USE))
        return L"Close the crosshair widget in Xbox Game Bar, then run setup again.";
    if (error == HRESULT_FROM_WIN32(ERROR_PACKAGE_ALREADY_EXISTS) || error == HRESULT_FROM_WIN32(ERROR_INSTALL_PACKAGE_DOWNGRADE))
        return L"Windows already has a different widget build with this or a newer version. Use a newer crosshair-rs setup to update it.";
    return L"Windows could not install Game Bar support.\n" + std::wstring(hresult_error(error).message());
}

bool needs_reboot(UINT result) {
    return result == ERROR_SUCCESS_REBOOT_REQUIRED || result == ERROR_SUCCESS_REBOOT_INITIATED;
}

void deferred_startup(fs::path const& installed, std::wstring const& enabled) {
    auto prefix = L"\"" + (installed / L"crosshair-engine.exe").wstring() + L"\" --configure-startup ";
    constexpr auto key = L"Software\\Microsoft\\Windows\\CurrentVersion\\RunOnce";
    auto name = std::wstring(channel) + L" Finish setup";
    auto existing = registry_string(HKEY_CURRENT_USER, key, name);
    if (!existing.empty() && existing != prefix + L"true" && existing != prefix + L"false") {
        if (!enabled.empty()) fail(L"A different startup command already uses the setup name.");
        return;
    }
    if (enabled.empty()) {
        if (!existing.empty()) check_win32(RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name.c_str()));
    } else {
        auto value = prefix + enabled;
        check_win32(RegSetKeyValueW(HKEY_CURRENT_USER, key, name.c_str(), REG_SZ, value.c_str(),
                   static_cast<DWORD>((value.size()+1)*sizeof(wchar_t))));
    }
}

std::wstring product_info(std::wstring const& code, HKEY hive, wchar_t const* property, bool allow_missing = false) {
    DWORD length{};
    auto context = hive == HKEY_LOCAL_MACHINE ? MSIINSTALLCONTEXT_MACHINE : MSIINSTALLCONTEXT_USERUNMANAGED;
    auto result = MsiGetProductInfoExW(code.c_str(), nullptr, context, property, nullptr, &length);
    if (allow_missing && (result == ERROR_UNKNOWN_PROPERTY || result == ERROR_UNKNOWN_PRODUCT)) return {};
    if (result != ERROR_MORE_DATA) check_win32(result);
    std::wstring value(length + 1, L'\0');
    ++length;
    check_win32(MsiGetProductInfoExW(code.c_str(), nullptr, context, property, value.data(), &length));
    value.resize(length);
    return value;
}

void verify_product(std::wstring const& code, HKEY hive) {
    if (product_info(code, hive, INSTALLPROPERTY_INSTALLEDPRODUCTNAME) != product)
        fail(L"Windows Installer could not verify the registered desktop application.");
}

void redirect_shortcuts(fs::path const& from, fs::path const& to, bool shortcut, bool startup) {
    if (shortcut) set_shortcut(to, true, true, from);
    if (startup && _wcsicmp(registry_string(HKEY_CURRENT_USER, run_key, channel).c_str(), startup_command(from).c_str()) == 0) {
        auto value = startup_command(to);
        check_win32(RegSetKeyValueW(HKEY_CURRENT_USER, run_key, channel, REG_SZ,
                    value.c_str(), static_cast<DWORD>((value.size() + 1) * sizeof(wchar_t))));
    }
}

struct MsiTransaction {
    PMSIHANDLE transaction;
    handle owner_event;
    bool active = true;

    MsiTransaction() { check_win32(MsiBeginTransactionW(product, 0, &transaction, owner_event.put())); }
    void commit() { check_win32(MsiEndTransaction(MSITRANSACTIONSTATE_COMMIT)); active = false; }
    void rollback() {
        if (active) MsiEndTransaction(MSITRANSACTIONSTATE_ROLLBACK);
        active = false;
    }
    ~MsiTransaction() { rollback(); }
};

void restore_product(Installation const& desktop, std::wstring const& code, fs::path const& recovery) {
    MsiTransaction repair;
    auto state = product_info(code, desktop.hive, INSTALLPROPERTY_PRODUCTSTATE, true);
    auto local = product_info(code, desktop.hive, INSTALLPROPERTY_LOCALPACKAGE, true);
    // MSI can restore the files while dropping the cached package needed for repair and uninstall.
    if (state.empty() || state == L"1" || local.empty() || !fs::is_regular_file(local)) {
        const bool shared = desktop.hive == HKEY_LOCAL_MACHINE;
        MsiSetInternalUI(static_cast<INSTALLUILEVEL>(INSTALLUILEVEL_NONE | (shared ? INSTALLUILEVEL_UACONLY : 0)), nullptr);
        auto original = L"REBOOT=ReallySuppress INSTALLFOLDER=\"" + desktop.path.wstring() + L"\"";
        if (shared) original += L" ALLUSERS=1";
        if (!state.empty()) {
            auto retired = MsiInstallProductW(recovery.c_str(), (original + L" REINSTALLMODE=v REMOVE=ALL").c_str());
            if (!needs_reboot(retired)) check_win32(retired);
        }
        auto restored = MsiInstallProductW(recovery.c_str(), original.c_str());
        if (!needs_reboot(restored)) check_win32(restored);
    }
    repair.commit();
}

UINT move_desktop(Installation const& desktop, fs::path const& requested, fs::path const& msi, std::wstring const& options) {
    wchar_t order[32]{};
    {
        PMSIHANDLE package;
        check_win32(MsiOpenPackageExW(msi.c_str(), MSIOPENPACKAGEFLAGS_IGNOREMACHINESTATE, &package));
        DWORD length = static_cast<DWORD>(std::size(order));
        check_win32(MsiGetPropertyW(package, L"DesktopVersionOrder", order, &length));
    }
    auto code = registry_string(desktop.hive, arp_key, L"ProductCode");
    verify_product(code, desktop.hive);
    auto cached = product_info(code, desktop.hive, INSTALLPROPERTY_LOCALPACKAGE);
    auto source = open_file(cached, GENERIC_READ, FILE_SHARE_READ);
    auto recovery = msi.parent_path() / L"previous-desktop.msi";
    check_bool(CopyFileW(cached.c_str(), recovery.c_str(), TRUE));
    struct RemoveBackup { fs::path path; ~RemoveBackup() { DeleteFileW(path.c_str()); } } cleanup{recovery};
    auto backup = open_file(recovery, GENERIC_READ, FILE_SHARE_READ);
    if (digest(backup.get()) != digest(source.get())) fail(L"Could not verify the original installer for recovery.");
    source.close();
    const bool shortcut = find_shortcut(shortcut_path(), desktop.path) == Shortcut::desktop;
    const bool startup = _wcsicmp(registry_string(HKEY_CURRENT_USER, run_key, channel).c_str(), startup_command(desktop.path).c_str()) == 0;
    MsiTransaction transaction;
    bool removed_old{}, redirecting{};
    try {
        auto current = installation();
        if (current.hive != desktop.hive || _wcsicmp(current.path.c_str(), desktop.path.c_str()) != 0 ||
            registry_string(current.hive, arp_key, L"ProductCode") != code)
            fail(L"The installation changed. Close setup and open it again.");
        auto installed_order = registry_string(desktop.hive, arp_key, L"VersionOrder");
        if (installed_order.empty() || installed_order > order) fail(L"Use the same or a newer installer to move crosshair-rs.");
        auto removed = MsiConfigureProductExW(code.c_str(), INSTALLLEVEL_DEFAULT, INSTALLSTATE_ABSENT, L"REBOOT=ReallySuppress");
        if (!needs_reboot(removed)) check_win32(removed);
        removed_old = true;
        MsiSetInternalUI(INSTALLUILEVEL_NONE, nullptr);
        auto result = MsiInstallProductW(msi.c_str(), options.c_str());
        if (!needs_reboot(result)) check_win32(result);
        redirecting = true;
        redirect_shortcuts(desktop.path, requested, shortcut, startup);
        transaction.commit();
        return needs_reboot(removed) ? removed : result;
    } catch (...) {
        transaction.rollback();
        auto shell_error = S_OK;
        try {
            if (redirecting) redirect_shortcuts(requested, desktop.path, shortcut, startup);
        } catch (...) { shell_error = to_hresult(); }
        if (removed_old) restore_product(desktop, code, recovery);
        check_hresult(shell_error);
        throw;
    }
}

struct SetupOptions {
    std::wstring mode, package, package_hash, destination, shortcut, startup, widget_hash, widget, previous;
};

int install(SetupOptions const& choices) {
    const bool moving = choices.mode == L"move-user" || choices.mode == L"move-shared";
    if (choices.widget != L"1" && choices.widget != L"0" && choices.widget != L"keep") throw hresult_invalid_argument();
    const bool deploy = moving || choices.mode == L"install" || choices.mode == L"update";
    auto desktop = deploy ? installation() : Installation{};
    auto msi = fs::path(choices.package);
    auto parents = lock_parents(msi.parent_path());
    auto file = open_file(msi, GENERIC_READ, FILE_SHARE_READ);
    if (digest(file.get()) != choices.package_hash || MsiVerifyPackageW(msi.c_str()) != ERROR_SUCCESS)
        fail(L"The installer is damaged. Download a fresh copy of setup.");
    const bool add_widget = deploy && (choices.widget == L"1" || (choices.widget == L"keep" && has_gamebar()));
    auto component = msi.parent_path() / L"gamebar.exe";
    handle widget;
    if (add_widget || !deploy) {
        widget = open_file(component, GENERIC_READ, FILE_SHARE_READ);
        if (digest(widget.get()) != choices.widget_hash) fail(L"The bundled Game Bar component is damaged. Download setup again.");
        if (choices.mode == L"export-gamebar") {
            check_bool(CopyFileW(component.c_str(), choices.destination.c_str(), TRUE));
            return 0;
        }
        if (run_setup_child(component, L"/S /VERIFYONLY"))
            fail(L"The bundled Game Bar component could not be verified. Download setup again.");
    }
    if (choices.mode == L"verify") return 0;
    auto const& installed = desktop.path;
    auto requested = clean_path(choices.destination);
    if (requested.empty()) throw hresult_invalid_argument();
    if (choices.mode == L"update" && installed.empty()) fail(L"The installed desktop application could not be found.");
    if (moving) {
        if (installed.empty() || _wcsicmp(installed.c_str(), clean_path(choices.previous).c_str()) != 0 ||
            (choices.mode == L"move-shared") != (desktop.hive == HKEY_LOCAL_MACHINE))
            fail(L"The installation changed. Close setup and open it again.");
        if (desktop.hive == HKEY_LOCAL_MACHINE && !registry_string(HKEY_CURRENT_USER, arp_key, L"ProductCode").empty())
            fail(L"A personal installation already exists for this account.");
        if (overlapping_paths(installed, requested)) fail(L"Choose a folder outside the existing installation.");
        if (!registry_string(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\RunOnce",
                             std::wstring(channel) + L" Finish setup").empty())
            fail(L"Restart Windows to finish the previous setup before moving crosshair-rs.");
    } else if (!installed.empty() && _wcsicmp(requested.c_str(), installed.c_str()) != 0)
        fail(L"Run setup using the current installation folder.");
    const bool per_user = moving || desktop.hive == HKEY_CURRENT_USER;
    auto protected_path = protect_install_path(requested, per_user);
    auto local = known_folder(FOLDERID_LocalAppData);
    if (overlapping_paths(requested, local / L"crosshair-rs") || overlapping_paths(requested, local / L"Packages"))
        fail(L"Choose an application folder outside your saved data and Windows packages.");
    if ((installed.empty() || moving) && fs::exists(requested) && !fs::is_empty(requested))
        fail(L"The selected folder already contains files. Choose a new or empty folder.");
    check_closed(installed);
    HWND owner{};
    MsiSetInternalUI(static_cast<INSTALLUILEVEL>(INSTALLUILEVEL_NONE | (desktop.hive == HKEY_LOCAL_MACHINE ? INSTALLUILEVEL_UACONLY : 0)), &owner);
    auto options = L"REBOOT=ReallySuppress INSTALLFOLDER=\"" + requested.wstring() + L"\"";
    if (!per_user) options += L" ALLUSERS=1";
    if (!installed.empty() && !moving) {
        MSIHANDLE handle{};
        check_win32(MsiOpenPackageExW(msi.c_str(), MSIOPENPACKAGEFLAGS_IGNOREMACHINESTATE, &handle));
        wchar_t code[40]{};
        DWORD length = static_cast<DWORD>(std::size(code));
        auto status = MsiGetPropertyW(handle, L"ProductCode", code, &length);
        MsiCloseHandle(handle);
        check_win32(status);
        if (registry_string(desktop.hive, arp_key, L"ProductCode") == code)
            options += L" REINSTALL=ALL REINSTALLMODE=amus";
    }
    auto result = moving ? move_desktop(desktop, requested, msi, options) : MsiInstallProductW(msi.c_str(), options.c_str());
    if (!needs_reboot(result)) check_win32(result);
    try {
        migrate_legacy({per_user ? HKEY_CURRENT_USER : HKEY_LOCAL_MACHINE, requested});
        if (choices.shortcut == L"1" || choices.shortcut == L"0") set_shortcut(requested, choices.shortcut == L"1");
        if (choices.startup == L"1" || choices.startup == L"disable") {
            if (needs_reboot(result)) deferred_startup(requested, choices.startup == L"1" ? L"true" : L"false");
            else { configure_startup(requested, choices.startup == L"1"); deferred_startup(requested, L""); }
        }
        RegDeleteKeyW(HKEY_CURRENT_USER, pending_key.c_str());
        if (add_widget) {
            auto status = run_setup_child(component, L"/S");
            if (status) {
                auto error = HRESULT_FROM_WIN32(status);
                throw hresult_error(error, gamebar_install_error(error));
            }
        } else if (choices.widget == L"0") {
            remove_gamebar();
        }
    } catch (...) {
        throw hresult_error(to_hresult(), L"Desktop files were installed. Run setup again to finish.\n\n" + std::wstring(to_message()));
    }
    return static_cast<int>(result);
}

void save_removal_choice(bool remove_data) {
    DWORD value = remove_data ? 1 : 0;
    check_win32(RegSetKeyValueW(HKEY_CURRENT_USER, pending_key.c_str(), L"RemoveData", REG_DWORD, &value, sizeof(value)));
}

std::array<handle, 2> lock_update_cache(fs::path const& data) {
    auto updates = data / L"updates";
    auto attr = attributes(updates);
    if (attr == INVALID_FILE_ATTRIBUTES || !(attr & FILE_ATTRIBUTE_DIRECTORY) || (attr & FILE_ATTRIBUTE_REPARSE_POINT)) return {};
    auto directory = open_file(updates, FILE_READ_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE);
    try {
        return {std::move(directory), open_file(updates / L"update.lock", GENERIC_READ | GENERIC_WRITE, 0, OPEN_ALWAYS)};
    } catch (hresult_error const& error) {
        if (error.code() == HRESULT_FROM_WIN32(ERROR_SHARING_VIOLATION))
            fail(L"An update is running. Wait for it to finish before uninstalling crosshair-rs.");
        throw;
    }
}

void erase_caches(fs::path const& data) {
    for (auto name : {L"updates", L"staging"}) {
        auto path = data / name;
        auto attr = attributes(path);
        if (attr != INVALID_FILE_ATTRIBUTES && (attr & FILE_ATTRIBUTE_DIRECTORY)) erase_tree(path);
    }
}

int uninstall(bool remove_data) {
    auto desktop = installation();
    auto installed = desktop.path;
    auto code = registry_string(desktop.hive, arp_key, L"ProductCode");
    auto pending = installed.empty() && code.empty();
    if (pending) installed = clean_path(registry_string(HKEY_CURRENT_USER, pending_key, L"InstallLocation"));
    if (installed.empty()) fail(L"The desktop installation could not be found.");
    if (pending) save_removal_choice(remove_data);
    else {
        verify_product(code, desktop.hive);
        check_closed(installed);
    }
    auto data = data_directory();
    std::vector<handle> parents;
    handle directory, writer;
    std::array<handle, 2> updater;
    if (attributes(data) != INVALID_FILE_ATTRIBUTES) {
        parents = lock_parents(data.parent_path());
        directory = open_file(data, FILE_READ_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE);
        writer = lock_store(data);
        updater = lock_update_cache(data);
    }
    UINT result{};
    if (!pending) {
        save_removal_choice(remove_data);
        check_win32(RegSetKeyValueW(HKEY_CURRENT_USER, pending_key.c_str(), L"InstallLocation", REG_SZ,
                    installed.c_str(), static_cast<DWORD>((installed.native().size()+1)*sizeof(wchar_t))));
        HWND owner{};
        MsiSetInternalUI(static_cast<INSTALLUILEVEL>(INSTALLUILEVEL_NONE |
                         (desktop.hive == HKEY_LOCAL_MACHINE ? INSTALLUILEVEL_UACONLY : 0)), &owner);
        result = MsiConfigureProductExW(code.c_str(), INSTALLLEVEL_DEFAULT, INSTALLSTATE_ABSENT, L"REBOOT=ReallySuppress");
        if (result != ERROR_SUCCESS && !needs_reboot(result)) {
            RegDeleteKeyW(HKEY_CURRENT_USER, pending_key.c_str());
            check_win32(result);
        }
    }
    try {
        deferred_startup(installed, L"");
        set_startup(installed, false);
        set_shortcut(installed, false);
        remove_gamebar();
        updater = {};
        if (directory) {
            if (remove_data) {
                writer.close();
                directory.close();
                erase_tree(data);
            } else erase_caches(data);
        }
        check_win32(RegDeleteKeyW(HKEY_CURRENT_USER, pending_key.c_str()));
    } catch (...) {
        auto message = L"The application was removed. Run the setup EXE with /UNINSTALL to finish cleaning up this account.\n\n" +
                       std::wstring(to_message());
        throw hresult_error(to_hresult(), message);
    }
    return static_cast<int>(result);
}

#include <pluginapi.h>

// Each call leaves the first argument on the NSIS stack for the return code.
int run(stack_t& output) noexcept {
    const bool quiet = wcscmp(output.text, L"silent") == 0;
    try {
        auto pop = [&]() {
            auto entry = output.next;
            if (!entry) throw hresult_invalid_argument();
            std::wstring value(entry->text);
            output.next = entry->next;
            GlobalFree(entry);
            return value;
        };
        auto mode = pop();
        if (mode == L"personal") return personal_setup();
        init_apartment(apartment_type::multi_threaded);
        struct Apartment { ~Apartment() { uninit_apartment(); } } apartment;
        // A probe returns 0 for present, 1 for absent and 2 for unreadable.
        try {
            if (mode == L"startup-enabled") return startup_enabled() ? 0 : 1;
            if (mode == L"has-gamebar") return has_gamebar() ? 0 : 1;
            if (mode == L"has-shortcut") {
                auto link = find_shortcut(shortcut_path(), installation().path);
                return link == Shortcut::desktop || link == Shortcut::legacy ? 0 : 1;
            }
        } catch (...) { return 2; }
        if (mode == L"migrate") {
            migrate_legacy(installation());
            return 0;
        }
        if (mode == L"uninstall") {
            auto remove = pop();
            if (remove != L"0" && remove != L"1") throw hresult_invalid_argument();
            return uninstall(remove == L"1");
        }
        if (mode == L"install" || mode == L"move-user" || mode == L"move-shared" ||
            mode == L"verify" || mode == L"update" || mode == L"export-gamebar")
            return install({mode, pop(), pop(), pop(), pop(), pop(), pop(), pop(), pop()});
        throw hresult_invalid_argument();
    } catch (...) {
        auto error = to_hresult();
        if (!quiet && error != HRESULT_FROM_WIN32(ERROR_INSTALL_USEREXIT)) {
            auto message = to_message();
            MessageBoxW(nullptr, message.c_str(), product, MB_OK | MB_ICONERROR);
        }
        return HRESULT_FACILITY(error) == FACILITY_WIN32 ? HRESULT_CODE(error) : static_cast<int>(error);
    }
}

extern "C" __declspec(dllexport) void __cdecl Run(HWND, int capacity, wchar_t*, stack_t** stack, extra_parameters*) noexcept {
    int result{};
    try {
        // NSIS owns its UI apartment. WinRT deployment needs a separate MTA.
        std::thread([&] { result = run(**stack); }).join();
    } catch (...) {
        result = static_cast<int>(to_hresult());
    }
    _itow_s(result, (*stack)->text, capacity, 10);
}
