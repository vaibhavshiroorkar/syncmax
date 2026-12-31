import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../rust/api/app.dart';
import 'line_icon.dart';
import 'motion.dart';
import 'parts.dart';
import 'theme.dart';

/// One line of the tree.
typedef TreeRow = ({String path, String name, int depth, bool hasDirs});

/// Which folders of the tree are open, and what is in them (D55). The page
/// keeps it, so a window made narrow and wide again shows the same tree.
class TreeModel extends ChangeNotifier {
  TreeModel({
    required this.c,
    required this.folder,
    required this.mark,
    required String current,
  }) {
    show(current);
  }

  final AppController c;
  final FolderInfo folder;

  /// Another value means that the folders may differ.
  final Object Function() mark;

  /// The directory the page shows.
  String get current => _current;
  String _current = '';

  /// Why the tree could not be read, if so.
  String? get error => _error;
  String? _error;

  /// The folder's top is always open, and not in here.
  final _open = <String>{};
  Map<String, List<DirInfo>> _levels = const {};
  Object? _seen;
  bool _loading = false;
  bool _again = false;
  bool _disposed = false;

  bool isOpen(String dir) => dir.isEmpty || _open.contains(dir);

  /// The page went to [dir]: open the way to it.
  void show(String dir) {
    _current = dir;
    final above = _above(dir).where((d) => d.isNotEmpty).toList();
    final more = above.any((d) => !_open.contains(d));
    _open.addAll(above);
    notifyListeners();
    if (more) load();
  }

  void toggle(String dir) {
    final opens = !_open.remove(dir);
    if (opens) _open.add(dir);
    notifyListeners();
    if (opens) load();
  }

  /// Every line that shows, from the top down.
  List<TreeRow> get rows {
    final out = <TreeRow>[
      (path: '', name: folder.name, depth: 0, hasDirs: false),
    ];
    void add(String dir, int depth) {
      for (final d in _levels[dir] ?? const <DirInfo>[]) {
        out.add((path: d.path, name: d.name, depth: depth, hasDirs: d.hasDirs));
        if (d.hasDirs && _open.contains(d.path)) add(d.path, depth + 1);
      }
    }

    add('', 1);
    return out;
  }

  /// Read again if the folder changed, or the last try failed.
  void follow() {
    if (_error != null || mark() != _seen) load();
  }

  /// Read every open level in one call, so that they fit together. Does
  /// nothing while no tree shows.
  Future<void> load() async {
    if (!hasListeners) return;
    if (_loading) {
      _again = true;
      return;
    }
    _loading = true;
    do {
      _again = false;
      _seen = mark();
      final dirs = [
        '',
        for (final d in _open)
          if (_above(d).every(isOpen)) d,
      ];
      try {
        final got = await c.app.listDirs(folderId: folder.id, dirs: dirs);
        _levels = {for (var i = 0; i < dirs.length; i++) dirs[i]: got[i]};
        _error = null;
        _forgetGone(dirs);
      } catch (e) {
        _error = errorText(e);
      }
      if (_disposed) return;
      notifyListeners();
    } while (_again);
    _loading = false;
  }

  /// Close what is not there any more, with all that was open in it.
  void _forgetGone(List<String> asked) {
    final there = {
      for (final level in _levels.values)
        for (final d in level) d.path,
    };
    final way = _above(_current).toSet();
    for (final d in asked) {
      if (d.isEmpty || there.contains(d) || way.contains(d)) continue;
      _open.removeWhere((o) => o == d || o.startsWith('$d/'));
    }
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}

/// The directories above [dir], the folder's top ('') first.
Iterable<String> _above(String dir) sync* {
  if (dir.isEmpty) return;
  yield '';
  for (var i = dir.indexOf('/'); i >= 0; i = dir.indexOf('/', i + 1)) {
    yield dir.substring(0, i);
  }
}

/// The folders of a synced folder as a tree, beside its files on a PC
/// (D55). A click on a name goes there, the arrow opens and closes it. It
/// follows the folder by itself, like the list.
class FolderTree extends StatefulWidget {
  const FolderTree({super.key, required this.model, required this.onGo});

  static const double width = 260;

  final TreeModel model;
  final ValueChanged<String> onGo;

  @override
  State<FolderTree> createState() => _FolderTreeState();
}

class _FolderTreeState extends State<FolderTree> {
  final _scroll = ScrollController();

  TreeModel get _model => widget.model;

  /// What shows: the model's rows, and those that ease out of it.
  late List<TreeRow> _rows = _model.rows;
  final _fresh = <String>{};
  Set<String> _leaving = const {};
  Timer? _exit;

  /// The first answer shows at once, with the page.
  late bool _eases = _rows.length > 1;

  /// The directory last scrolled to.
  String? _shown;
  Timer? _reveal;

  @override
  void initState() {
    super.initState();
    _model.addListener(_update);
    _model.c.addListener(_follow);
    _model.c.looks.addListener(_follow);
    _model.load();
  }

  @override
  void dispose() {
    _model.removeListener(_update);
    _model.c.removeListener(_follow);
    _model.c.looks.removeListener(_follow);
    _exit?.cancel();
    _reveal?.cancel();
    _scroll.dispose();
    super.dispose();
  }

  void _follow() {
    if (ModalRoute.of(context)?.isCurrent ?? true) _model.follow();
  }

  void _update() {
    final want = {for (final r in _model.rows) r.path};
    final gone = {
      for (final r in _rows)
        if (!want.contains(r.path)) r.path,
    };
    _exit?.cancel();
    if (gone.isEmpty || Motion.off(context)) {
      _settle();
    } else {
      setState(() => _leaving = gone);
      _exit = Timer(Motion.exit, _settle);
    }
  }

  void _settle() {
    final had = {for (final r in _rows) r.path};
    setState(() {
      _rows = _model.rows;
      _leaving = const {};
      if (_eases) {
        _fresh.addAll(_rows.map((r) => r.path).where((p) => !had.contains(p)));
      }
      _eases = _rows.length > 1;
    });
    final grows = _fresh.isNotEmpty && !Motion.off(context);
    // What is off screen now is not new when it scrolls into view.
    WidgetsBinding.instance.addPostFrameCallback((_) => _fresh.clear());

    final current = _model.current;
    if (_shown == current || !_rows.any((r) => r.path == current)) return;
    _shown = current;
    _reveal?.cancel();
    if (grows) {
      _reveal = Timer(Motion.enter, _scrollToCurrent);
    } else {
      WidgetsBinding.instance.addPostFrameCallback((_) => _scrollToCurrent());
    }
  }

  void _scrollToCurrent() {
    if (!mounted || !_scroll.hasClients) return;
    final i = _rows.indexWhere((r) => r.path == _model.current);
    if (i < 0) return;
    final height = _TreeRow.height(context);
    final at = _scroll.position;
    final top = Space.s + i * height;
    if (top >= at.pixels && top + height <= at.pixels + at.viewportDimension) {
      return;
    }
    final to = (top - (at.viewportDimension - height) / 2).clamp(
      0.0,
      at.maxScrollExtent,
    );
    if (Motion.off(context)) {
      _scroll.jumpTo(to);
    } else {
      _scroll.animateTo(to, duration: Motion.enter, curve: Motion.curve);
    }
  }

  @override
  Widget build(BuildContext context) {
    final c = MaxColors.of(context);
    final error = _model.error;
    return Container(
      width: FolderTree.width,
      decoration: BoxDecoration(
        border: Border(right: BorderSide(color: c.line)),
      ),
      child: Material(
        color: c.side,
        child: Column(
          children: [
            Expanded(
              child: ListView.builder(
                key: const Key('folder-tree'),
                controller: _scroll,
                padding: const EdgeInsets.all(Space.s),
                itemCount: _rows.length,
                findChildIndexCallback: (key) {
                  final path = (key as ValueKey<String>).value;
                  final i = _rows.indexWhere((r) => r.path == path);
                  return i < 0 ? null : i;
                },
                itemBuilder: (context, i) => _row(_rows[i]),
              ),
            ),
            if (error != null)
              Padding(
                padding: const EdgeInsets.all(Space.s),
                child: Note(danger: true, child: Text(error)),
              ),
          ],
        ),
      ),
    );
  }

  Widget _row(TreeRow r) => EasedItem(
    key: ValueKey(r.path),
    isNew: _fresh.contains(r.path),
    leaving: _leaving.contains(r.path),
    child: _TreeRow(
      row: r,
      open: _model.isOpen(r.path),
      current: r.path == _model.current,
      onGo: () => widget.onGo(r.path),
      onToggle: () => _model.toggle(r.path),
    ),
  );
}

class _TreeRow extends StatelessWidget {
  const _TreeRow({
    required this.row,
    required this.open,
    required this.current,
    required this.onGo,
    required this.onToggle,
  });

  final TreeRow row;
  final bool open;
  final bool current;
  final VoidCallback onGo;
  final VoidCallback onToggle;

  static const double _arrow = 28;

  /// Every row is as high, so a row's place is known before it is built.
  static double height(BuildContext context) =>
      math.max(36, MediaQuery.textScalerOf(context).scale(24));

  /// Right opens and Left closes the row that has the focus.
  KeyEventResult _key(FocusNode _, KeyEvent e) {
    final toggles = e.logicalKey == LogicalKeyboardKey.arrowRight
        ? !open
        : e.logicalKey == LogicalKeyboardKey.arrowLeft && open;
    if (e is! KeyDownEvent || !row.hasDirs || !toggles) {
      return KeyEventResult.ignored;
    }
    onToggle();
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final c = MaxColors.of(context);
    final height = _TreeRow.height(context);
    final style = Theme.of(context).textTheme.labelLarge!;
    // Deep down the name keeps its room.
    final indent = math.max(0, math.min(row.depth, 8) - 1) * Space.m;
    return Semantics(
      label: row.name,
      selected: current,
      expanded: row.hasDirs ? open : null,
      child: Focus(
        canRequestFocus: false,
        skipTraversal: true,
        onKeyEvent: _key,
        child: AnimatedContainer(
          duration: Motion.of(context, Motion.exit),
          height: height,
          decoration: BoxDecoration(
            color: c.accentSoft.withValues(alpha: current ? null : 0),
            borderRadius: BorderRadius.circular(height / 2),
          ),
          child: InkWell(
            key: Key('tree-${row.path}'),
            borderRadius: BorderRadius.circular(height / 2),
            onTap: onGo,
            child: Padding(
              padding: EdgeInsets.only(left: indent + Space.xs, right: Space.m),
              child: Row(
                children: [
                  if (row.hasDirs)
                    _toggle()
                  else
                    SizedBox(width: row.depth == 0 ? Space.s : _arrow),
                  const LineIcon(LinePaths.folder, size: 18),
                  const SizedBox(width: Space.s),
                  Expanded(
                    child: ExcludeSemantics(
                      child: _Name(
                        row.name,
                        style: current
                            ? style.copyWith(fontWeight: FontWeight.w600)
                            : style,
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _toggle() => Builder(
    builder: (context) => IconButton(
      key: Key('tree-open-${row.path}'),
      tooltip: open ? 'Close ${row.name}' : 'Open ${row.name}',
      style: const ButtonStyle(
        padding: WidgetStatePropertyAll(EdgeInsets.zero),
        minimumSize: WidgetStatePropertyAll(Size.square(_arrow)),
        fixedSize: WidgetStatePropertyAll(Size.square(_arrow)),
        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      ),
      onPressed: onToggle,
      icon: AnimatedRotation(
        turns: open ? 0.25 : 0,
        duration: Motion.of(context, Motion.exit),
        curve: Motion.curve,
        child: const LineIcon(LinePaths.chevronRight, size: 16),
      ),
    ),
  );
}

/// A name on one line; one that is cut off shows whole under the mouse.
class _Name extends StatelessWidget {
  const _Name(this.name, {required this.style});

  final String name;
  final TextStyle style;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      final painter = TextPainter(
        text: TextSpan(text: name, style: style),
        textDirection: Directionality.of(context),
        textScaler: MediaQuery.textScalerOf(context),
        maxLines: 1,
      )..layout(maxWidth: box.maxWidth);
      final cut = painter.didExceedMaxLines;
      painter.dispose();
      final text = Text(
        name,
        style: style,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
      );
      return cut ? Tooltip(message: name, child: text) : text;
    },
  );
}
