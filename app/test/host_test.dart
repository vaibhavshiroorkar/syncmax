// The commands the desktop host hands to the OS for "Open" and "Show in
// folder" (D24). Pure functions, so no process starts here.

import 'package:flutter_test/flutter_test.dart';
import 'package:syncmax/src/host.dart';

void main() {
  const docs = r'C:\Users\me\My Documents';

  test('Windows opens with Explorer and selects with /select,', () {
    expect(openCommand('windows', docs, 'Reports/plan a.docx'), [
      'explorer.exe',
      r'C:\Users\me\My Documents\Reports\plan a.docx',
    ]);
    expect(openCommand('windows', docs, ''), ['explorer.exe', docs]);
    // Explorer's documented form: "/select," then the path on its own.
    expect(showCommand('windows', docs, 'notes.txt'), [
      'explorer.exe',
      '/select,',
      r'C:\Users\me\My Documents\notes.txt',
    ]);
  });

  test('a location with a trailing separator gets no second one', () {
    expect(localPath('windows', r'D:\', 'a/b.txt'), r'D:\a\b.txt');
    expect(localPath('linux', '/home/me/', 'a/b.txt'), '/home/me/a/b.txt');
  });

  test('macOS reveals; Linux opens the folder that holds the file', () {
    expect(showCommand('macos', '/Users/me/docs', 'a/b.txt'), [
      'open',
      '-R',
      '/Users/me/docs/a/b.txt',
    ]);
    expect(showCommand('linux', '/home/me/docs', 'a/b.txt'), [
      'xdg-open',
      '/home/me/docs/a',
    ]);
    expect(showCommand('linux', '/home/me/docs', 'b.txt'), [
      'xdg-open',
      '/home/me/docs',
    ]);
  });
}
