// Parts of the Files page (D51): the path back up, and what shows while
// files are picked.

import 'package:material_ui/material_ui.dart';

import 'line_icon.dart';
import 'motion.dart';
import 'theme.dart';

/// Where the page is in its folder: `Documents > Reports > 2026`. Each
/// part but the last leads there. A long path starts scrolled to its end.
/// At the folder's top it is only the folder's name, and as high, so that
/// nothing below it moves from folder to folder (D56).
class Crumbs extends StatelessWidget {
  const Crumbs({
    super.key,
    required this.top,
    required this.dir,
    required this.onUp,
  });

  /// The folder's name.
  final String top;

  /// Folder-relative, with `/`; '' for the folder's top.
  final String dir;

  /// Called with how many levels to go up.
  final ValueChanged<int> onUp;

  static const _style = ButtonStyle(
    padding: WidgetStatePropertyAll(EdgeInsets.symmetric(horizontal: Space.s)),
  );

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme.labelLarge!;
    final soft = MaxColors.of(context).inkSoft;
    final parts = dir.isEmpty ? const <String>[] : dir.split('/');
    final here = parts.isEmpty ? top : parts.last;
    final up = [
      for (var i = 0; i < parts.length; i++)
        (
          name: i == 0 ? top : parts[i - 1],
          dir: parts.take(i).join('/'),
          levels: parts.length - i,
        ),
    ];
    return Align(
      alignment: Alignment.centerLeft,
      child: SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        reverse: true,
        child: Row(
          children: [
            for (final p in up) ...[
              Tooltip(
                message: 'Go to ${p.name}',
                child: TextButton(
                  key: Key('crumb-${p.dir}'),
                  style: _style,
                  onPressed: () => onUp(p.levels),
                  child: Text(p.name, style: text.copyWith(color: soft)),
                ),
              ),
              LineIcon(LinePaths.chevronRight, size: 16, color: soft),
            ],
            // A button too, so that the row is as high with no other in it.
            Semantics(
              label: here,
              excludeSemantics: true,
              child: TextButton(
                style: _style,
                onPressed: null,
                child: Text(here, style: text),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// Whether an item is picked: a ring, filled with a check once it is.
class PickMark extends StatelessWidget {
  const PickMark({super.key, required this.picked});

  final bool picked;

  @override
  Widget build(BuildContext context) {
    final c = MaxColors.of(context);
    return AnimatedContainer(
      duration: Motion.of(context, Motion.exit),
      width: 24,
      height: 24,
      decoration: BoxDecoration(
        shape: BoxShape.circle,
        color: picked ? c.ink : c.page,
        border: Border.all(color: picked ? c.ink : c.inkSoft, width: 1.5),
      ),
      child: picked
          ? LineIcon(LinePaths.check, size: 16, color: c.onAccent)
          : null,
    );
  }
}

/// One thing to do with the picked files. [run] gets the button's context,
/// to open a menu at it.
typedef PickAction = ({
  String id,
  String icon,
  String label,
  void Function(BuildContext context) run,
});

/// The actions for the picked files, along the bottom of the page.
class PickBar extends StatelessWidget {
  const PickBar({super.key, required this.actions});

  final List<PickAction> actions;

  @override
  Widget build(BuildContext context) {
    final c = MaxColors.of(context);
    return DecoratedBox(
      decoration: BoxDecoration(
        color: c.page,
        border: Border(top: BorderSide(color: c.line)),
      ),
      child: SafeArea(
        top: false,
        child: Center(
          heightFactor: 1,
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: Space.contentMax),
            child: Padding(
              padding: const EdgeInsets.all(Space.s),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  for (final a in actions) Expanded(child: _PickButton(a)),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _PickButton extends StatelessWidget {
  const _PickButton(this.action);

  final PickAction action;

  @override
  Widget build(BuildContext context) {
    final color = action.id == 'delete'
        ? MaxColors.of(context).danger
        : MaxColors.of(context).ink;
    return Semantics(
      button: true,
      child: InkWell(
        key: Key('pick-${action.id}'),
        borderRadius: BorderRadius.circular(Radii.field),
        onTap: () => action.run(context),
        child: Padding(
          padding: const EdgeInsets.symmetric(
            horizontal: Space.xs,
            vertical: Space.s,
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              LineIcon(action.icon, size: 22, color: color),
              const SizedBox(height: Space.xs),
              Text(
                action.label,
                textAlign: TextAlign.center,
                style: Theme.of(context).textTheme.labelSmall!
                    .copyWith(color: color),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
