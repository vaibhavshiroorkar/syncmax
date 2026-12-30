// The family's line icons (docs/DESIGN.md, Icons): SVG path data on a
// 24-unit grid, stroked 1.8 wide with round caps and joins. Paths marked
// "Readmax" are copied from readmax/src/ui/Icon.tsx; the others are drawn
// here in the same style.

import 'package:material_ui/material_ui.dart';
import 'package:path_parsing/path_parsing.dart';

import 'theme.dart';

abstract final class LinePaths {
  static const back = 'M15 5l-7 7 7 7'; // Readmax
  static const check = 'M5 12.5l4.5 4.5L19 7.5'; // Readmax
  static const folder = 'M3 6.5h6l2 2h10v10.5H3z'; // Readmax
  static const refresh =
      'M19.5 12a7.5 7.5 0 1 1-2.2-5.3M19.5 4v4h-4'; // Readmax
  static const warning = 'M12 3.5 21 19.5H3zM12 10v4.5M12 17h.01'; // Readmax
  static const phone =
      'M8 3h8a1 1 0 0 1 1 1v16a1 1 0 0 1-1 1H8a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM10.5 18h3'; // Readmax "screen"
  static const arrowDown = 'M12 5v14M6 13l6 6 6-6';
  static const plus = 'M12 5v14M5 12h14'; // Readmax
  static const box = 'M5 5h14v14H5z';
  static const boxChecked = 'M5 5h14v14H5zM8 12l3 3 5-6';
  static const chevronDown = 'M6 9.5l6 6 6-6';
  static const folderPlus = 'M3 6.5h6l2 2h10v10.5H3zM12 11v6M9 14h6';
  static const done =
      'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM8.2 12.3l2.6 2.6 5-5.2';
  static const clock = 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 7.5V12l3 2';
  static const pause = 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM10 9v6M14 9v6';
  static const play = 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM10 8.5v7l5.5-3.5z';
  // Two sliders: a folder's settings (D25).
  static const sliders =
      'M4 7h8.5M17.5 7H20M4 17h2.5M11.5 17H20'
      'M15 4.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5z'
      'M9 14.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5z';
  static const qr =
      'M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h2.5v2.5H14zM20 14v.01M17.25 17.25h.01M20 20h.01M14 20h.01M20 17.25v.01';
  static const scan = 'M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5M4 12h16';
  static const image =
      'M4 5h16v14H4zM4 15.5l5-5 5.5 5.5M13 14l2.5-2.5L20 16M15.5 8.5h.01';
  static const info =
      'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 11v5.5M12 7.5h.01'; // Readmax
  static const search =
      'M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13zM15.5 15.5 20 20'; // Readmax
  static const file = 'M6 3h8l4 4v14H6zM14 3v4h4'; // Readmax
  static const video = 'M4 5h16v14H4zM10 9v6l5-3z';
  static const camera =
      'M4 7.5h4l1.5-2.5h5L16 7.5h4V19H4z'
      'M12 9.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7z';
  static const music =
      'M9 17.5V6l10-2v11.5'
      'M6.5 15a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5z'
      'M16.5 13a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5z';

  /// [file] with lines of text.
  static const document = 'M6 3h8l4 4v14H6zM14 3v4h4M9 12h6M9 16h6';
  static const archive = 'M4 5h16v4H4zM5.5 9v10h13V9M10 13h4';

  /// Lines that get shorter: the order of a list.
  static const cloud =
      'M7.5 18.5H16.5A4.25 4.25 0 0 0 17.6 10.2A5.75 5.75 0 0 0 6.6 9.1'
      'A4.75 4.75 0 0 0 7.5 18.5z';
  static const sort = 'M4 7h16M4 12h11M4 17h6';
  static const grid =
      'M4 4h6.5v6.5H4zM13.5 4H20v6.5h-6.5zM4 13.5h6.5V20H4z'
      'M13.5 13.5H20V20h-6.5z';
  static const rows =
      'M9 6.5h11M9 12h11M9 17.5h11M4.5 6.5h.01M4.5 12h.01M4.5 17.5h.01';

  /// A box with an arrow going up out of it.
  static const share = 'M12 15V4M8 8l4-4 4 4M7 11H5v9h14v-9h-2';
  static const trash =
      'M4.5 7h15M9.5 7V4.5h5V7M6.5 7l1 12.5h9l1-12.5M10.3 10.5v5.5'
      'M13.7 10.5v5.5';
  static const close = 'M6 6l12 12M18 6 6 18'; // Readmax
  /// [refresh] turned back, with clock hands: past versions.
  static const history =
      'M4.5 12a7.5 7.5 0 1 0 2.2-5.3M4.5 4v4h4M12 8.5V12l2.5 1.5';

  /// Two sheets, one behind the other: a file and its conflict copy.
  static const copies = 'M9 3h7l3 3v11H9zM16 3v3h3M6 7v14h9';

  /// Three dots: more actions for a row.
  static const more = 'M5 12h.01M12 12h.01M19 12h.01';
  static const chevronRight = 'M9.5 6l6 6-6 6';

  /// A box with an arrow leaving it: hand something to another app.
  static const external = 'M13 4h7v7M20 4l-9 9M18 14v6H4V6h6';

  /// A gear with eight teeth: the app's settings (a folder's are
  /// [sliders]).
  static const gear =
      'M18.5 10L21.1 10.6L21.1 13.4L18.5 14L18 15.2L19.4 17.4L17.4 19.4'
      'L15.2 18L14 18.5L13.4 21.1L10.6 21.1L10 18.5L8.8 18L6.6 19.4'
      'L4.6 17.4L6 15.2L5.5 14L2.9 13.4L2.9 10.6L5.5 10L6 8.8L4.6 6.6'
      'L6.6 4.6L8.8 6L10 5.5L10.6 2.9L13.4 2.9L14 5.5L15.2 6L17.4 4.6'
      'L19.4 6.6L18 8.8z'
      'M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z';
}

/// A line icon from [LinePaths]. Takes its color and size from the
/// surrounding [IconTheme], as [Icon] does, so it works inside buttons.
class LineIcon extends StatelessWidget {
  const LineIcon(
    this.path, {
    super.key,
    this.size,
    this.color,
    this.semanticLabel,
  });

  final String path;
  final double? size;
  final Color? color;
  final String? semanticLabel;

  @override
  Widget build(BuildContext context) {
    final theme = IconTheme.of(context);
    final side = size ?? theme.size ?? 24;
    final icon = SizedBox.square(
      dimension: side,
      child: CustomPaint(
        painter: _StrokePainter(
          _parse(path),
          color ?? theme.color ?? MaxColors.of(context).ink,
          grid: 24,
          stroke: 1.8,
        ),
      ),
    );
    if (semanticLabel == null) return ExcludeSemantics(child: icon);
    return Semantics(
      label: semanticLabel,
      child: ExcludeSemantics(child: icon),
    );
  }
}

final _cache = <String, Path>{};

Path _parse(String data) => _cache.putIfAbsent(data, () {
  final b = _PathBuilder();
  writeSvgPathDataToPath(data, b);
  return b.path;
});

class _PathBuilder extends PathProxy {
  final path = Path();

  @override
  void moveTo(double x, double y) => path.moveTo(x, y);

  @override
  void lineTo(double x, double y) => path.lineTo(x, y);

  @override
  void cubicTo(
    double x1,
    double y1,
    double x2,
    double y2,
    double x3,
    double y3,
  ) => path.cubicTo(x1, y1, x2, y2, x3, y3);

  @override
  void close() => path.close();
}

class _StrokePainter extends CustomPainter {
  _StrokePainter(
    this.path,
    this.color, {
    required this.grid,
    required this.stroke,
  });

  final Path path;
  final Color color;
  final double grid;
  final double stroke;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(size.width / grid);
    canvas.drawPath(
      path,
      Paint()
        ..color = color
        ..style = PaintingStyle.stroke
        ..strokeWidth = stroke
        ..strokeCap = StrokeCap.round
        ..strokeJoin = StrokeJoin.round,
    );
  }

  @override
  bool shouldRepaint(_StrokePainter old) =>
      old.path != path || old.color != color;
}
