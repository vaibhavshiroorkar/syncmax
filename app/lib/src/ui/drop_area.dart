import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../host.dart';
import '../rust/api/app.dart';
import '../words.dart';
import 'line_icon.dart';
import 'motion.dart';
import 'theme.dart';

/// Files dragged from Explorer onto [child] are copied into [dir] of
/// [folder] (D46). A phone has no dragging between apps, so there it is
/// just the child.
class DropArea extends StatefulWidget {
  const DropArea({
    super.key,
    required this.c,
    required this.folder,
    this.dir = '',
    this.radius = 0,
    required this.child,
  });

  final AppController c;
  final FolderInfo folder;

  /// Folder-relative, with `/`; '' for the folder's top.
  final String dir;

  /// Of the corners of [child].
  final double radius;
  final Widget child;

  @override
  State<DropArea> createState() => _DropAreaState();
}

class _DropAreaState extends State<DropArea> {
  StreamSubscription<DragEvent>? _drags;

  /// Files are held over this area, or being copied from here.
  bool _over = false;
  bool _copying = false;

  @override
  void initState() {
    super.initState();
    _drags = widget.c.host.drags.listen(_drag);
  }

  @override
  void dispose() {
    _drags?.cancel();
    super.dispose();
  }

  /// Every area hears every event: this one counts if the point is in it
  /// and its page is on top.
  bool _hit(DragEvent e) {
    final at = e.at;
    if (at == null || !(ModalRoute.of(context)?.isCurrent ?? true)) {
      return false;
    }
    final box = context.findRenderObject()! as RenderBox;
    final scaled = at / MediaQuery.devicePixelRatioOf(context);
    return box.size.contains(box.globalToLocal(scaled));
  }

  void _drag(DragEvent e) {
    final hit = !_copying && _hit(e);
    final dropped = e.dropped;
    final over = hit && dropped == null;
    if (over != _over) setState(() => _over = over);
    if (hit && dropped != null) _add(dropped);
  }

  Future<void> _add(List<String> paths) async {
    final messenger = ScaffoldMessenger.of(context);
    setState(() => _copying = true);
    String line;
    try {
      line = await widget.c.addDropped(widget.folder, widget.dir, paths);
    } catch (e) {
      line = errorText(e);
    } finally {
      if (mounted) setState(() => _copying = false);
    }
    messenger.showSnackBar(SnackBar(content: Text(line)));
  }

  @override
  Widget build(BuildContext context) {
    final c = MaxColors.of(context);
    final shown = _over || _copying;
    final into = widget.dir.isEmpty ? widget.folder.name : baseName(widget.dir);
    return Stack(
      children: [
        widget.child,
        Positioned.fill(
          child: IgnorePointer(
            child: AnimatedOpacity(
              opacity: shown ? 1 : 0,
              duration: Motion.of(context, shown ? Motion.enter : Motion.exit),
              curve: Motion.curve,
              child: Material(
                color: Color.alphaBlend(
                  c.accentSoft,
                  c.page,
                ).withValues(alpha: 0.94),
                borderRadius: BorderRadius.circular(widget.radius),
                child: ExcludeSemantics(
                  excluding: !shown,
                  child: Center(
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        const LineIcon(LinePaths.plus, size: 22),
                        const SizedBox(width: Space.s),
                        Flexible(
                          child: Text(
                            _copying ? 'Adding to $into ...' : 'Add to $into',
                            overflow: TextOverflow.ellipsis,
                            style: Theme.of(context).textTheme.titleSmall,
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}
