#include "single_start.h"

#include <cstdint>
#include <string>

namespace single_start {
namespace {

constexpr LRESULT kShown = 1;
// How long another start may take to make its window and answer.
constexpr ULONGLONG kAnswerMs = 10000;
// One that is quitting still answers, and ends within this time.
constexpr DWORD kQuitMs = 5000;

// Names the home, as the app and the `syncmax` command choose it: a test
// with a SYNCMAX_HOME of its own must not find the installed Syncmax.
const std::wstring& Name() {
  static const std::wstring name = [] {
    std::wstring home;
    const DWORD size = ::GetEnvironmentVariableW(L"SYNCMAX_HOME", nullptr, 0);
    if (size > 0) {
      home.resize(size);
      home.resize(::GetEnvironmentVariableW(L"SYNCMAX_HOME", home.data(), size));
    }
    // FNV-1a: a path is too long for these names and has backslashes.
    uint64_t hash = 14695981039346656037ull;
    for (const wchar_t c : home) {
      hash = (hash ^ static_cast<uint64_t>(c)) * 1099511628211ull;
    }
    return L"Local\\dev.syncmax.start." + std::to_wstring(hash);
  }();
  return name;
}

BOOL CALLBACK FindMarked(HWND window, LPARAM found) {
  if (!::GetPropW(window, Name().c_str())) return TRUE;
  *reinterpret_cast<HWND*>(found) = window;
  return FALSE;
}

bool ShowOther() {
  HWND window = nullptr;
  ::EnumWindows(FindMarked, reinterpret_cast<LPARAM>(&window));
  if (!window) return false;
  // Only the program the user just opened may bring a window to the front.
  DWORD process = 0;
  ::GetWindowThreadProcessId(window, &process);
  ::AllowSetForegroundWindow(process);
  DWORD_PTR answer = 0;
  return ::SendMessageTimeoutW(window, Message(), 0, 0, SMTO_ABORTIFHUNG, 1000,
                               &answer) &&
         answer == kShown;
}

}  // namespace

bool Claim(bool minimised) {
  // Never closed: Windows lets go of it when this process ends.
  const HANDLE mutex = ::CreateMutexW(nullptr, FALSE, Name().c_str());
  // The lock in the home still keeps a second Syncmax out.
  if (!mutex) return true;
  const auto ours = [mutex](DWORD wait) {
    const DWORD got = ::WaitForSingleObject(mutex, wait);
    return got == WAIT_OBJECT_0 || got == WAIT_ABANDONED;
  };
  if (ours(0)) return true;
  if (minimised) return false;
  const ULONGLONG end = ::GetTickCount64() + kAnswerMs;
  while (::GetTickCount64() < end) {
    if (ShowOther()) return ours(kQuitMs);
    if (ours(100)) return true;
  }
  ::MessageBoxW(nullptr,
                L"Syncmax is already open, but it does not answer. End it in "
                L"Task Manager, then open it again.",
                L"Syncmax", MB_OK | MB_ICONWARNING);
  return false;
}

void Mark(HWND window) {
  ::SetPropW(window, Name().c_str(), reinterpret_cast<HANDLE>(1));
}

void Unmark(HWND window) { ::RemovePropW(window, Name().c_str()); }

UINT Message() {
  static const UINT message = ::RegisterWindowMessageW(L"dev.syncmax.show");
  return message;
}

LRESULT Show(HWND window) {
  ::ShowWindow(window, ::IsIconic(window) ? SW_RESTORE : SW_SHOW);
  ::SetForegroundWindow(window);
  return kShown;
}

}  // namespace single_start
