#include "drop_target.h"

#include <flutter/standard_method_codec.h>
#include <shellapi.h>

#include <iostream>
#include <string>
#include <utility>

#include "utils.h"

namespace {

using flutter::EncodableList;
using flutter::EncodableMap;
using flutter::EncodableValue;

FORMATETC FilesFormat() {
  return {CF_HDROP, nullptr, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};
}

// The dropped paths. Asks for each length first: a path may well be longer
// than MAX_PATH.
EncodableList Paths(IDataObject* data) {
  EncodableList paths;
  FORMATETC format = FilesFormat();
  STGMEDIUM medium = {};
  if (FAILED(data->GetData(&format, &medium))) {
    return paths;
  }
  const HDROP drop = static_cast<HDROP>(medium.hGlobal);
  const UINT count = ::DragQueryFileW(drop, 0xFFFFFFFF, nullptr, 0);
  for (UINT i = 0; i < count; i++) {
    const UINT length = ::DragQueryFileW(drop, i, nullptr, 0);
    std::wstring path(length + 1, L'\0');
    ::DragQueryFileW(drop, i, path.data(), length + 1);
    paths.emplace_back(Utf8FromUtf16(path.c_str()));
  }
  ::ReleaseStgMedium(&medium);
  return paths;
}

}  // namespace

DropTarget::DropTarget(HWND window, flutter::BinaryMessenger* messenger)
    : window_(window),
      channel_(std::make_unique<flutter::MethodChannel<EncodableValue>>(
          messenger, "dev.syncmax/drop",
          &flutter::StandardMethodCodec::GetInstance())) {
  // Without it a drop still works, only the picture is missing.
  ::CoCreateInstance(CLSID_DragDropHelper, nullptr, CLSCTX_INPROC_SERVER,
                     IID_PPV_ARGS(&picture_));
  const HRESULT result = ::RegisterDragDrop(window_, this);
  if (FAILED(result)) {
    std::cerr << "drag and drop is off: error " << result << std::endl;
  }
}

void DropTarget::Stop() {
  ::RevokeDragDrop(window_);
  channel_ = nullptr;
}

HRESULT DropTarget::QueryInterface(REFIID iid, void** out) {
  if (iid == IID_IUnknown || iid == IID_IDropTarget) {
    *out = static_cast<IDropTarget*>(this);
    AddRef();
    return S_OK;
  }
  *out = nullptr;
  return E_NOINTERFACE;
}

ULONG DropTarget::AddRef() { return ++references_; }

ULONG DropTarget::Release() {
  const ULONG left = --references_;
  if (left == 0) {
    delete this;
  }
  return left;
}

DWORD DropTarget::Effect(DWORD allowed) const {
  return has_files_ ? allowed & DROPEFFECT_COPY : DROPEFFECT_NONE;
}

void DropTarget::Send(const char* method, POINTL at, EncodableList paths) {
  if (!channel_) {
    return;
  }
  POINT point = {at.x, at.y};
  ::ScreenToClient(window_, &point);
  channel_->InvokeMethod(
      method, std::make_unique<EncodableValue>(EncodableMap{
                  {EncodableValue("x"), EncodableValue(double(point.x))},
                  {EncodableValue("y"), EncodableValue(double(point.y))},
                  {EncodableValue("paths"), EncodableValue(std::move(paths))},
              }));
}

HRESULT DropTarget::DragEnter(IDataObject* data, DWORD keys, POINTL at,
                              DWORD* effect) {
  FORMATETC format = FilesFormat();
  has_files_ = data->QueryGetData(&format) == S_OK;
  *effect = Effect(*effect);
  if (picture_) {
    POINT point = {at.x, at.y};
    picture_->DragEnter(window_, data, &point, *effect);
  }
  if (*effect != DROPEFFECT_NONE) {
    Send("over", at);
  }
  return S_OK;
}

HRESULT DropTarget::DragOver(DWORD keys, POINTL at, DWORD* effect) {
  *effect = Effect(*effect);
  if (picture_) {
    POINT point = {at.x, at.y};
    picture_->DragOver(&point, *effect);
  }
  if (*effect != DROPEFFECT_NONE) {
    Send("over", at);
  }
  return S_OK;
}

HRESULT DropTarget::DragLeave() {
  if (picture_) {
    picture_->DragLeave();
  }
  if (has_files_) {
    Send("leave", {});
  }
  has_files_ = false;
  return S_OK;
}

HRESULT DropTarget::Drop(IDataObject* data, DWORD keys, POINTL at,
                         DWORD* effect) {
  *effect = Effect(*effect);
  if (picture_) {
    POINT point = {at.x, at.y};
    picture_->Drop(data, &point, *effect);
  }
  if (*effect != DROPEFFECT_NONE) {
    Send("drop", at, Paths(data));
  }
  has_files_ = false;
  return S_OK;
}
