// Compile-only verification against the installed Windows SDK.
#include <windows.h>
#include <shlobj.h>
#include <type_traits>
#include <cstddef>
using Pick = PIDLIST_ABSOLUTE (WINAPI *)(LPBROWSEINFOW);
using Resolve = BOOL (WINAPI *)(PCIDLIST_ABSOLUTE, PWSTR, DWORD, GPFIDL_FLAGS);
using Callback = int (CALLBACK *)(HWND, UINT, LPARAM, LPARAM);
static_assert(std::is_same<decltype(&SHBrowseForFolderW),Pick>::value);
static_assert(std::is_same<decltype(&SHGetPathFromIDListEx),Resolve>::value);
static_assert(std::is_same<BFFCALLBACK,Callback>::value);
static_assert(sizeof(DWORD)==4 && sizeof(GPFIDL_FLAGS)==4 && sizeof(BOOL)==4);
static_assert(sizeof(BROWSEINFOW)==8*sizeof(void*) && alignof(BROWSEINFOW)==alignof(void*));
#define FIELD(f,i) static_assert(offsetof(BROWSEINFOW,f)==i*sizeof(void*))
FIELD(hwndOwner,0);
FIELD(pidlRoot,1);
FIELD(pszDisplayName,2);
FIELD(lpszTitle,3);
FIELD(ulFlags,4);
FIELD(lpfn,5);
FIELD(lParam,6);
FIELD(iImage,7);
