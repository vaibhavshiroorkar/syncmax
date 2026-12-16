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
  static const plus = 'M12 5v14M5 12h14'; // Readmax
  static const chevronDown = 'M6 9.5l6 6 6-6';
  static const folderPlus = 'M3 6.5h6l2 2h10v10.5H3zM12 11v6M9 14h6';
  static const done =
      'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM8.2 12.3l2.6 2.6 5-5.2';
  static const clock = 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 7.5V12l3 2';
  static const pause = 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM10 9v6M14 9v6';
  static const qr =
      'M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h2.5v2.5H14zM20 14v.01M17.25 17.25h.01M20 20h.01M14 20h.01M20 17.25v.01';
  static const scan = 'M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5M4 12h16';
  static const image =
      'M4 5h16v14H4zM4 15.5l5-5 5.5 5.5M13 14l2.5-2.5L20 16M15.5 8.5h.01';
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

/// The app's mark: a white monoline S on the #111111 tile, as in the app
/// icon (app/icon/icon.svg) and Readmax's brand mark.
class BrandMark extends StatelessWidget {
  const BrandMark({super.key, this.size = 36});

  /// The S from app/icon/icon.svg, on that file's 512-unit grid.
  static const _s = 'M305 170.6A64 52 0 1 0 256 256A64 52 0 1 1 207 341.4';

  final double size;

  @override
  Widget build(BuildContext context) {
    final c = MaxColors.of(context);
    return Container(
      width: size,
      height: size,
      decoration: BoxDecoration(
        color: MaxColors.markTile,
        borderRadius: BorderRadius.circular(size * Radii.mark / 36),
        // On a dark page the tile needs an edge to read as a tile.
        border: Border.all(
          color: Theme.of(context).brightness == Brightness.dark
              ? c.line
              : MaxColors.markTile,
        ),
      ),
      child: CustomPaint(
        painter: _StrokePainter(
          _parse(_s),
          const Color(0xFFFFFFFF),
          grid: 512,
          stroke: 52,
        ),
      ),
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
