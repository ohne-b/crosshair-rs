#include <windows.h>
#include <shlobj.h>
#include <winrt/base.h>
#include <filesystem>
#include <fstream>
#include <iostream>

namespace fs = std::filesystem;

winrt::handle migrate_data(fs::path const&, fs::path const&);
void erase_tree(fs::path const&);
std::vector<winrt::handle> protect_install_path(fs::path const&, bool);
fs::path known_folder(REFKNOWNFOLDERID);
bool overlapping_paths(fs::path const&, fs::path const&);
void require_startup_approval(DWORD, DWORD);
bool needs_user_token(TOKEN_ELEVATION_TYPE, DWORD);
bool needs_reboot(UINT);
std::wstring gamebar_install_error(HRESULT);
std::array<winrt::handle, 2> lock_update_cache(fs::path const&);
void erase_caches(fs::path const&);
void write_shortcut(fs::path const&, fs::path const&);

void require(bool value, char const* message) {
    if (!value) throw std::runtime_error(message);
}

int wmain(int count, wchar_t** argv) {
    try {
        winrt::init_apartment();
        if (count == 4 && std::wstring_view(argv[1]) == L"--check-shortcut") {
            auto link = winrt::create_instance<IShellLinkW>(CLSID_ShellLink);
            winrt::check_hresult(link.as<IPersistFile>()->Load(argv[2], STGM_READ));
            wchar_t path[MAX_PATH]{};
            winrt::check_hresult(link->GetPath(path, MAX_PATH, nullptr, SLGP_RAWPATH));
            require(fs::path(path) == argv[3], "customized shortcut changed target across x86/x64");
            return 0;
        }
        if (count != 3) return 1;
        require(!needs_user_token(TokenElevationTypeDefault, 1) &&
                needs_user_token(TokenElevationTypeFull, 1) &&
                !needs_user_token(TokenElevationTypeLimited, 1),
                "setup misclassified an elevated per-user token");
        require(gamebar_install_error(E_ACCESSDENIED).find(L"same Windows account") != std::wstring::npos &&
                gamebar_install_error(HRESULT_FROM_WIN32(ERROR_CANCELLED)).find(L"canceled") != std::wstring::npos &&
                gamebar_install_error(HRESULT_FROM_WIN32(ERROR_PACKAGES_IN_USE)).find(L"Close the crosshair widget") != std::wstring::npos,
                "Game Bar errors did not identify the failed operation");
        require(needs_reboot(3010) && needs_reboot(1641) && !needs_reboot(0) && !needs_reboot(1603),
                "installer reboot results were misclassified");
        for (DWORD state : {2u, 6u}) require_startup_approval(state, 12);
        for (DWORD state : {3u, 7u, 4u, 0x102u}) {
            bool rejected{};
            try { require_startup_approval(state, 12); } catch (winrt::hresult_error const&) { rejected = true; }
            require(rejected, "setup allowed a disabled or unrecognized Windows startup setting");
        }
        const fs::path root(argv[1]);
        const auto source = root / L"old";
        const auto target = root / L"local" / L"Desktop";
        const auto external = root / L"outside" / L"keep";
        fs::create_directories(source / L"assets");
        fs::create_directories(source / L"updates");
        std::ofstream(source / L"state.json") << "saved";
        std::ofstream(source / L"assets" / L"image") << "image";
        std::ofstream(source / L"updates" / L"journal") << "old coordinator";
        std::ofstream(external) << "preserve";
        const auto staging = source / L"staging";
        fs::rename(root / L"link", staging);
        bool linked_staging{};
        try { migrate_data(source, target); linked_staging = true; } catch (...) {}
        require(!linked_staging && !fs::exists(target), "migration used a linked staging folder");
        fs::rename(staging, root / L"link");

        const auto interrupted = staging / L"desktop-migration";
        fs::create_directories(interrupted / L"assets");
        std::ofstream(interrupted / L"state.json") << "partial copy";
        std::ofstream(interrupted / L"unpublished") << "stale";
        std::ofstream(staging / L"another-job") << "unrelated";
        fs::create_hard_link(external, interrupted / L"old-link");
        auto data_lock = migrate_data(source, target);
        require(fs::file_size(target / L"state.json") == 5 && fs::file_size(source / L"state.json") == 5 &&
                fs::exists(target / L"assets" / L"image") && !fs::exists(target / L"updates") &&
                !fs::exists(target / L"unpublished") && !fs::exists(interrupted) &&
                fs::exists(staging / L"another-job") && fs::file_size(external) == 8,
                "retry did not discard only the interrupted copy and publish the original data");
        bool busy{};
        try { migrate_data(source, target); } catch (...) { busy = true; }
        require(busy, "migration did not exclude an active writer");
        data_lock.close();
        migrate_data(source, root / L"local" / L"acl-test");
        migrate_data(source, target);
        std::ofstream(target / L"state.json") << "new settings";
        bool conflict{};
        try { migrate_data(source, target); } catch (...) { conflict = true; }
        require(conflict && fs::file_size(target / L"state.json") == 12 && fs::file_size(source / L"state.json") == 5,
                "a retry overwrote conflicting settings");

        fs::rename(root / L"link", target / L"updates");
        require(!lock_update_cache(target)[0] && !fs::exists(external.parent_path() / L"update.lock"),
                "uninstall followed a linked update folder");
        fs::rename(target / L"updates", root / L"link");
        fs::create_directories(target / L"updates" / L"job");
        std::ofstream(target / L"updates" / L"job" / L"setup.exe") << "cached";
        std::ofstream(target / L"updates" / L"current.json") << "stale journal";
        auto coordinator = lock_update_cache(target);
        bool updating{};
        try { lock_update_cache(target); } catch (...) { updating = true; }
        require(updating, "uninstaller admitted a concurrent update coordinator");
        coordinator = {};
        fs::create_directory(target / L"staging");
        std::ofstream(target / L"staging" / L"import") << "scratch";
        fs::create_hard_link(external, target / L"staging" / L"linked-file");
        erase_caches(target);
        require(fs::exists(target / L"assets" / L"image") && fs::file_size(target / L"state.json") == 12 &&
                fs::file_size(external) == 8 && !fs::exists(target / L"staging") && !fs::exists(target / L"updates"),
                "default uninstall failed to separate saved data from transient files");

        fs::rename(root / L"link", source / L"linked");
        bool followed{};
        try { migrate_data(source, root / L"local" / L"Other"); followed = true; } catch (...) {}
        require(!followed && !fs::exists(root / L"local" / L"Other"), "migration followed a junction");
        fs::rename(source / L"linked", target / L"linked");
        fs::create_hard_link(external, target / L"linked-file");
        winrt::check_bool(SetFileAttributesW(external.c_str(), FILE_ATTRIBUTE_READONLY));
        winrt::check_bool(SetFileAttributesW((target / L"assets").c_str(), FILE_ATTRIBUTE_READONLY));
        erase_tree(target);
        require(!fs::exists(target) && fs::file_size(external) == 8 &&
                (GetFileAttributesW(external.c_str()) & FILE_ATTRIBUTE_READONLY), "cleanup crossed or modified a link");

        write_shortcut(root / L"editor.lnk", fs::path(argv[2]) / L"crosshair-rs QA");
        protect_install_path(fs::path(argv[2]) / L"crosshair-rs", false);
        protect_install_path(known_folder(FOLDERID_LocalAppData) / L"Programs" / L"crosshair-test-folder" / L"app", true);
        for (bool per_user : {false, true}) {
            bool accepted{};
            try { protect_install_path(root / L"public" / L"app", per_user); accepted = true; } catch (...) {}
            require(!accepted, "accepted an install directory writable by other accounts");
        }
        require(overlapping_paths(root / L"local", root / L"LOCAL" / L"new data") &&
                overlapping_paths(root / L"local" / L"new data", root / L"local") &&
                !overlapping_paths(root / L"local-app", root / L"local"), "incorrect install/data folder overlap");
        std::cout << "Desktop migration, conflict recovery, writer exclusion, link cleanup and install scope permissions passed.\n";
        return 0;
    } catch (...) {
        std::wcerr << winrt::to_message().c_str() << '\n';
        return 1;
    }
}
