#ifndef RUNNER_DROP_TARGET_H_
#define RUNNER_DROP_TARGET_H_

#include <flutter/binary_messenger.h>
#include <flutter/encodable_value.h>
#include <flutter/method_channel.h>
#include <shlobj.h>
#include <wrl/client.h>

#include <memory>

// Tells Dart about files dragged over the window and dropped on it, over the
// channel "dev.syncmax/drop" (D46). Always a copy: the source keeps its files.
class DropTarget : public IDropTarget {
 public:
  // Starts at once. OLE must be initialized on this thread. The caller owns
  // the one reference and calls Stop before the window goes.
  DropTarget(HWND window, flutter::BinaryMessenger* messenger);

  // No more events; safe to call once the engine is about to end.
  void Stop();

  HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** out) override;
  ULONG STDMETHODCALLTYPE AddRef() override;
  ULONG STDMETHODCALLTYPE Release() override;
  HRESULT STDMETHODCALLTYPE DragEnter(IDataObject* data, DWORD keys,
                                      POINTL at, DWORD* effect) override;
  HRESULT STDMETHODCALLTYPE DragOver(DWORD keys, POINTL at,
                                     DWORD* effect) override;
  HRESULT STDMETHODCALLTYPE DragLeave() override;
  HRESULT STDMETHODCALLTYPE Drop(IDataObject* data, DWORD keys, POINTL at,
                                 DWORD* effect) override;

 private:
  virtual ~DropTarget() = default;

  // Copy if the source has files and allows it, else nothing.
  DWORD Effect(DWORD allowed) const;
  // Calls Dart with the point, in physical pixels of the window.
  void Send(const char* method, POINTL at, flutter::EncodableList paths = {});

  HWND window_;
  std::unique_ptr<flutter::MethodChannel<flutter::EncodableValue>> channel_;
  // Draws the picture of the dragged files while they are over the window.
  Microsoft::WRL::ComPtr<IDropTargetHelper> picture_;
  bool has_files_ = false;
  ULONG references_ = 1;
};

#endif  // RUNNER_DROP_TARGET_H_
