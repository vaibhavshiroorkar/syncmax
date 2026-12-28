import 'package:material_ui/material_ui.dart';

import 'line_icon.dart';
import 'theme.dart';

/// Lengths and curves of docs/DESIGN.md, Motion.
abstract final class Motion {
  static const enter = Duration(milliseconds: 280);
  static const exit = Duration(milliseconds: 180);
  static const curve = Cubic(0.32, 0.72, 0, 1);

  /// The OS setting that turns animations off.
  static bool off(BuildContext context) =>
      MediaQuery.disableAnimationsOf(context);

  static Duration of(BuildContext context, Duration d) =>
      off(context) ? Duration.zero : d;
}

/// Fades from one child to the next when the child's key changes. The
/// children fill the space.
class CrossFade extends StatelessWidget {
  const CrossFade({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => AnimatedSwitcher(
    duration: Motion.of(context, Motion.enter),
    layoutBuilder: (current, previous) =>
        Stack(fit: StackFit.expand, children: [...previous, ?current]),
    child: child,
  );
}

/// Grows and shrinks with its child instead of jumping.
class EasedHeight extends StatelessWidget {
  const EasedHeight({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => Motion.off(context)
      ? child
      : AnimatedSize(
          duration: Motion.enter,
          curve: Motion.curve,
          alignment: Alignment.topCenter,
          child: child,
        );
}

/// An item of the files list that eases in when it is new, eases out when
/// it goes, and in the grid glides to a new place (D45). Needs a key that
/// stays with the item.
class EasedItem extends StatefulWidget {
  const EasedItem({
    super.key,
    required this.isNew,
    required this.leaving,
    required this.child,
    this.cell,
  });

  /// Read once, when the item first shows.
  final bool isNew;
  final bool leaving;

  /// Where the item stands in the grid; null in a list, where the items
  /// around it make room instead.
  final Offset? cell;
  final Widget child;

  @override
  State<EasedItem> createState() => _EasedItemState();
}

class _EasedItemState extends State<EasedItem> with TickerProviderStateMixin {
  late final _show = AnimationController(
    vsync: this,
    duration: Motion.enter,
    reverseDuration: Motion.exit,
    value: widget.isNew ? 0 : 1,
  );
  late final _shown = CurvedAnimation(
    parent: _show,
    curve: Motion.curve,
    reverseCurve: Curves.easeIn,
  );
  late final _glide = AnimationController(
    vsync: this,
    duration: Motion.enter,
    value: 1,
  );

  /// Where the glide starts, from the item's place.
  Offset _from = Offset.zero;

  Offset get _offset => _from * (1 - Motion.curve.transform(_glide.value));

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (Motion.off(context)) {
      _show.value = widget.leaving ? 0 : 1;
      _glide.value = 1;
    } else if (!widget.leaving && _show.value < 1) {
      _show.forward();
    }
  }

  @override
  void didUpdateWidget(EasedItem old) {
    super.didUpdateWidget(old);
    if (Motion.off(context)) return;
    if (widget.leaving != old.leaving) {
      widget.leaving ? _show.reverse() : _show.forward();
    }
    final (now, before) = (widget.cell, old.cell);
    if (now != null && before != null && now != before) {
      // From where it is on screen, also in the middle of a glide.
      _from = before + _offset - now;
      _glide.forward(from: 0);
    }
  }

  @override
  void dispose() {
    _shown.dispose();
    _show.dispose();
    _glide.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final child = FadeTransition(opacity: _shown, child: widget.child);
    if (widget.cell == null) {
      return SizeTransition(sizeFactor: _shown, child: child);
    }
    return AnimatedBuilder(
      animation: _glide,
      builder: (_, child) => Transform.translate(offset: _offset, child: child),
      child: ScaleTransition(
        scale: Tween(begin: 0.92, end: 1.0).animate(_shown),
        child: child,
      ),
    );
  }
}

/// The ring in the place of a file that is on its way (D45): it fills with
/// what has come in, and turns while the file is [moving].
class ArrivingRing extends StatefulWidget {
  const ArrivingRing({
    super.key,
    required this.percent,
    required this.moving,
    required this.size,
  });

  /// Null before the first bytes.
  final int? percent;
  final bool moving;
  final double size;

  @override
  State<ArrivingRing> createState() => _ArrivingRingState();
}

class _ArrivingRingState extends State<ArrivingRing>
    with SingleTickerProviderStateMixin {
  late final _turn = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 1600),
  );

  void _sync() {
    if (widget.moving && !Motion.off(context)) {
      if (!_turn.isAnimating) _turn.repeat();
    } else {
      _turn.stop();
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _sync();
  }

  @override
  void didUpdateWidget(ArrivingRing old) {
    super.didUpdateWidget(old);
    _sync();
  }

  @override
  void dispose() {
    _turn.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final c = MaxColors.of(context);
    final percent = widget.percent;
    // A short arc from the start, so that the turning shows.
    final least = widget.moving ? 0.08 : 0.0;
    final filled = percent == null || percent / 100 < least
        ? least
        : percent / 100;
    return Center(
      child: SizedBox.square(
        dimension: widget.size,
        child: Stack(
          fit: StackFit.expand,
          children: [
            RotationTransition(
              turns: _turn,
              child: TweenAnimationBuilder(
                // The list is read once a second: fill until the next.
                duration: Motion.of(context, const Duration(seconds: 1)),
                tween: Tween(begin: filled, end: filled),
                builder: (_, value, _) => CircularProgressIndicator(
                  value: value,
                  strokeWidth: widget.size / 14,
                  strokeCap: StrokeCap.round,
                  color: c.ink,
                  backgroundColor: c.line,
                  semanticsLabel: 'On its way',
                ),
              ),
            ),
            Center(
              child: LineIcon(LinePaths.arrowDown, size: widget.size * 0.45),
            ),
          ],
        ),
      ),
    );
  }
}
