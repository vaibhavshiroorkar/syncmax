#ifndef RUNNER_SINGLE_START_H_
#define RUNNER_SINGLE_START_H_

#include <windows.h>

// One Syncmax window per home (D53). Closing the window leaves Syncmax in
// the notification area, so people open it again: that start shows the
// window that is there and ends.
namespace single_start {

// Whether this process is to open Syncmax. If not, another one has this
// home, and its window is on screen now unless |minimised|, a start at
// sign-in. Call before Flutter starts, on the main thread.
bool Claim(bool minimised);

// Lets later starts find |window|.
void Mark(HWND window);
void Unmark(HWND window);

// What a later start sends to a marked window. Answer with Show().
UINT Message();
LRESULT Show(HWND window);

}  // namespace single_start

#endif  // RUNNER_SINGLE_START_H_
