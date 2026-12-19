import 'package:flutter_test/flutter_test.dart';
import 'package:syncmax/src/words.dart';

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
}
