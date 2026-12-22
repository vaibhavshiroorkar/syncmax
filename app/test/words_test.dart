import 'package:flutter_test/flutter_test.dart';
import 'package:syncmax/src/words.dart';

import 'fakes.dart';

void main() {
  test('sizes use 1024 units with one decimal below 10', () {
    expect(sizeText(0), '0 bytes');
    expect(sizeText(1), '1 byte');
    expect(sizeText(1023), '1023 bytes');
    expect(sizeText(1536), '1.5 KB');
    expect(sizeText(12 * 1024 + 100), '12 KB');
    expect(sizeText(3565158), '3.4 MB');
    expect(sizeText(5 * 1024 * 1024 * 1024), '5.0 GB');
  });

  test('times are as short as is clear', () {
    final now = DateTime(2026, 12, 19, 10, 30);
    int ms(DateTime t) => t.millisecondsSinceEpoch;
    expect(whenText(ms(DateTime(2026, 12, 19, 8, 5)), now: now), 'today 08:05');
    expect(
      whenText(ms(DateTime(2026, 12, 18, 23, 59)), now: now),
      'yesterday 23:59',
    );
    expect(whenText(ms(DateTime(2026, 3, 2, 14, 2)), now: now), '2 Mar 14:02');
    expect(
      whenText(ms(DateTime(2025, 12, 18, 14, 2)), now: now),
      '18 Dec 2025 14:02',
    );
  });

  test('reasons read as words', () {
    expect(reasonText('replaced'), 'Replaced');
    expect(reasonText('conflict resolved'), 'Set aside in a conflict');
    expect(reasonText('something new'), 'Something new');
  });

  test('paths split at the last slash', () {
    expect(baseName('a/b/c.txt'), 'c.txt');
    expect(baseName('c.txt'), 'c.txt');
    expect(dirName('a/b/c.txt'), 'a/b');
    expect(dirName('c.txt'), '');
  });

  test('a file line names its size, time and device', () {
    clock = () => now;
    expect(
      fileMeta(fileItem('a.txt', size: 2100)),
      '2.1 KB, changed today 09:30 on Pixel 8',
    );
    expect(
      fileMeta(fileItem('a.txt', size: 1, madeOn: null)),
      '1 byte, changed today 09:30 on this device',
    );
    expect(fileMeta(fileItem('Reports', dir: true)), 'Folder');
  });

  test('a phone folder shows its path, not its tree URI', () {
    const tree = 'content://com.android.externalstorage.documents/tree/';
    expect(
      locationText('${tree}primary%3ADocuments%2FSyncmax'),
      'Documents/Syncmax',
    );
    expect(
      locationText('${tree}primary%3ADCIM%2FMy%20Photos'),
      'DCIM/My Photos',
    );
    expect(locationText('${tree}primary%3A'), 'Phone storage');
    expect(locationText('${tree}1234-5678%3AMusic'), '1234-5678:Music');
    expect(
      locationText(r'C:\Users\me\Documents\Syncmax'),
      r'C:\Users\me\Documents\Syncmax',
    );
    expect(locationText('/home/me/docs'), '/home/me/docs');
  });

  test('what waits to arrive for a file', () {
    expect(incomingText(fileItem('a.txt')), isNull);
    expect(
      incomingText(fileItem('a.txt', incomingFrom: 'DESK-PC')),
      'A newer version from DESK-PC is on its way',
    );
    expect(
      incomingText(
        fileItem('a.txt', incomingFrom: 'DESK-PC', incomingDeleted: true),
      ),
      'DESK-PC deleted it; that change is on its way',
    );
  });
}
