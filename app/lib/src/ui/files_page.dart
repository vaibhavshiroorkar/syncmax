import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../host.dart';
import '../rust/api/app.dart';
import '../words.dart';
import 'add_files_sheet.dart';
import 'arrange.dart';
import 'drop_area.dart';
import 'files_parts.dart';
import 'folder_tree.dart';
import 'history_page.dart';
import 'line_icon.dart';
import 'motion.dart';
import 'parts.dart';
import 'theme.dart';
import 'thumbs.dart';
import 'viewer.dart';

/// How many items one call asks Rust for. A folder may hold a million
/// files, so the list loads a page at a time as it scrolls (D24).
const filesPageSize = 200;

/// The most files that go to Android's share sheet at once: every address
/// travels in one message, which Android limits to 1 MB for the whole app.
const shareLimit = 100;

/// A window at least this wide has room for the folder tree.
const _treeFrom = 900.0;

/// One directory of a synced folder as the index knows it: subfolders
/// first, then files. Photos and text open here (D40), the rest in their
/// default app; a file's menu shows it in Explorer (or the Files app) or
/// opens its history. Back goes up a level: on a phone a subfolder opens as
/// a new page, on a PC in the same one, beside the folder tree (D55). A
/// search lists the matching files at any depth below, in the
/// same order and look (D39).
///
/// Add files copies picked files into the directory shown (D34), and so
/// does dropping them on the page (D46). The menu deletes on every device,
/// or removes from this one only (D47), renames, and moves within the
/// folder (D52). New folder makes one in the directory shown.
///
/// Several items can be picked for these at once (D51): a long press on a
/// phone, a click with Ctrl or Shift on a PC, or Select in a menu.
///
/// The list follows the folder by itself, and shows new files on their way
/// here in the place they will have (D45): [FileInfo.local] is false.
class FilesPage extends StatefulWidget {
  const FilesPage({
    super.key,
    required this.c,
    required this.folder,
    this.dir = '',
  });

  final AppController c;
  final FolderInfo folder;

  /// Where it opens: folder-relative, with `/`; '' for the folder's top.
  final String dir;

  @override
  State<FilesPage> createState() => _FilesPageState();
}

class _FilesPageState extends State<FilesPage>
    with SingleTickerProviderStateMixin {
  /// The directory shown.
  late String _dir = widget.dir;

  /// The directory of [items]: another one until the first page is there.
  late String _listed = widget.dir;

  /// How far a directory was loaded and scrolled when the page left it.
  final _left = <String, ({double offset, int count})>{};
  var _scroll = ScrollController();

  /// Fades in what another directory holds.
  late final _arrive = AnimationController(
    vsync: this,
    duration: Motion.exit,
    value: 1,
  );

  /// Null on a phone.
  late final TreeModel? _tree = _onePage
      ? TreeModel(
          c: widget.c,
          folder: widget.folder,
          mark: () => _mark,
          current: _dir,
        )
      : null;

  bool get _onePage => !widget.c.host.isPhone;

  final items = <FileInfo>[];

  /// Where the next page starts; null once the list is complete.
  String? next;
  bool started = false;
  bool loading = false;
  String? error;

  /// The page being fetched.
  Future<void>? _fetching;

  /// What the search field holds, and what the list was asked for.
  String typed = '';
  String search = '';
  Timer? _typing;

  late FileSort sort = widget.c.settings.filesSort;

  /// Counts the lists asked for: an answer for an older one is dropped.
  int _list = 0;

  /// The folder as it was when the list was last asked for.
  Object? _seen;
  bool _following = false;

  /// Items the last look added; they ease in when they first show.
  final _fresh = <String>{};

  /// Items that ease out before the list drops them.
  Set<String> _leaving = const {};

  /// Items being removed from this device: another one is asked first.
  final _removing = <String>{};

  /// The items picked, by path. While there are any, a tap picks or takes
  /// back. Only what is listed can be picked, so nothing out of sight is
  /// ever deleted.
  final _picked = <String, FileInfo>{};

  /// The last item picked or taken back; a Shift click picks from here.
  String? _anchor;
  bool _pickingAll = false;

  bool get _picking => _picked.isNotEmpty;

  bool get done => started && next == null;

  bool get grid => widget.c.settings.filesGrid;

  @override
  void initState() {
    super.initState();
    widget.c.addListener(_changed);
    widget.c.looks.addListener(_changed);
    HardwareKeyboard.instance.addHandler(_key);
    _more();
  }

  @override
  void dispose() {
    widget.c.removeListener(_changed);
    widget.c.looks.removeListener(_changed);
    HardwareKeyboard.instance.removeHandler(_key);
    _typing?.cancel();
    _tree?.dispose();
    _arrive.dispose();
    _scroll.dispose();
    super.dispose();
  }

  /// At every look at the folders, once a second while syncing, and when a
  /// page above this one chose another order.
  void _changed() {
    if (sort != widget.c.settings.filesSort) {
      sort = widget.c.settings.filesSort;
      _reload();
    } else if (_folder.inFlight > 0 || _mark != _seen) {
      _follow();
    }
  }

  /// The folder as it is now; the one the page opened with if it is gone.
  FolderInfo get _folder {
    for (final f in widget.c.folders) {
      if (f.id == widget.folder.id) return f;
    }
    return widget.folder;
  }

  /// Another value means that the list may differ.
  Object get _mark {
    final f = _folder;
    return (f.state, f.needs, f.inFlight, f.notSent, f.notApplied);
  }

  /// Rust gives at most 1,000 items, whatever [limit] says.
  Future<FileListing> _ask(String? cursor, {int limit = filesPageSize}) =>
      widget.c.app.listFiles(
        folderId: widget.folder.id,
        dir: _dir,
        sort: sort,
        search: search,
        cursor: cursor,
        limit: limit,
      );

  /// List again as far as it was loaded, and ease what differs into place.
  /// Not while a page above shows: a photo viewer counts on the items.
  Future<void> _follow() async {
    bool busy() =>
        !mounted || loading || !(ModalRoute.of(context)?.isCurrent ?? true);
    if (_following || busy() || (!started && error == null)) return;
    _following = true;
    _seen = _mark;
    final exit = Motion.of(context, Motion.exit);
    final list = _list;
    bool stale() => busy() || list != _list;
    try {
      final now = <FileInfo>[];
      String? at;
      do {
        // Each page reads the whole directory: ask for few.
        final left = math.max(filesPageSize, items.length - now.length);
        final page = await _ask(at, limit: left);
        now.addAll(page.items);
        at = page.next;
      } while (at != null && now.length < items.length);
      if (stale()) {
        _seen = null;
        return;
      }
      if (listEquals(now, items) && at == next && error == null) return;

      final had = {for (final f in items) f.path};
      final has = {for (final f in now) f.path};
      final gone = had.difference(has);
      if (gone.isNotEmpty && exit > Duration.zero) {
        setState(() => _leaving = gone);
        await Future<void>.delayed(exit);
        if (stale()) {
          _seen = null;
          if (mounted) setState(() => _leaving = const {});
          return;
        }
      }
      setState(() {
        _leaving = const {};
        if (started) _fresh.addAll(has.difference(had));
        items
          ..clear()
          ..addAll(now);
        next = at;
        started = true;
        error = null;
        final picked = {..._picked.keys};
        _picked.clear();
        _pick(now.where((f) => picked.contains(f.path)));
      });
      // What is off screen now is not new when it scrolls into view.
      WidgetsBinding.instance.addPostFrameCallback((_) => _fresh.clear());
    } catch (e) {
      // Ask again at the next look.
      _seen = null;
      if (!stale()) setState(() => error = errorText(e));
    } finally {
      _following = false;
    }
  }

  /// After a change made here: the folder's status may not tell of it.
  Future<void> _refresh() async {
    _tree?.load();
    await _follow();
  }

  /// The next page. Asked again meanwhile, it is still the same one.
  Future<void> _more({int limit = filesPageSize}) async {
    if (loading) return _fetching;
    if (!done) await (_fetching = _fetch(limit));
  }

  Future<void> _fetch(int limit) async {
    final list = _list;
    final first = !started;
    if (first) _seen = _mark;
    // Back in a directory: as much as it had, to scroll to the same place.
    final left = _listed == _dir ? null : _left[_dir];
    setState(() => loading = true);
    try {
      final got = <FileInfo>[];
      var at = next;
      do {
        final missing = (left?.count ?? 0) - got.length;
        final page = await _ask(at, limit: math.max(limit, missing));
        if (!mounted || list != _list) return;
        got.addAll(page.items);
        at = page.next;
      } while (at != null && got.length < (left?.count ?? 0));
      setState(() {
        if (first) items.clear();
        _show(left?.offset ?? 0);
        items.addAll(got);
        next = at;
        started = true;
        error = null;
      });
    } catch (e) {
      if (mounted && list == _list) {
        setState(() {
          if (_listed != _dir) items.clear();
          _show(0);
          error = errorText(e);
        });
      }
    } finally {
      if (mounted && list == _list) setState(() => loading = false);
    }
  }

  /// The list is now of [_dir], [offset] down.
  void _show(double offset) {
    if (_listed == _dir) return;
    _listed = _dir;
    final old = _scroll;
    _scroll = ScrollController(initialScrollOffset: offset);
    WidgetsBinding.instance.addPostFrameCallback((_) => old.dispose());
    if (!Motion.off(context)) _arrive.forward(from: 0);
  }

  /// Show another directory in this page. Ends the search and the
  /// selection, which are about the one before.
  void _go(String dir) {
    if (dir == _dir) return;
    if (_listed == _dir && search.isEmpty && _scroll.hasClients) {
      _left[_dir] = (offset: _scroll.offset, count: items.length);
    }
    _typing?.cancel();
    typed = '';
    search = '';
    _anchor = null;
    _dir = dir;
    _tree?.show(dir);
    _reload();
  }

  /// List again from the start. What shows stays until the answer comes.
  /// Ends the selection: the new list may not hold what was picked.
  Future<void> _reload() async {
    _list++;
    setState(() {
      next = null;
      started = false;
      loading = false;
      error = null;
      _picked.clear();
    });
    await _more();
  }

  /// Search once the user pauses: each search reads the whole folder's
  /// index.
  void _type(String text) {
    typed = text.trim();
    _typing?.cancel();
    _typing = Timer(const Duration(milliseconds: 250), () {
      if (typed == search) return;
      search = typed;
      _reload();
    });
  }

  Future<void> _view({FileSort? sort, bool? grid}) =>
      _os(() => widget.c.setFilesView(sort: sort, grid: grid));

  /// Run an OS hand-off; a refusal ("No app on this phone opens this kind
  /// of file") shows as a snack bar.
  Future<void> _os(Future<void> Function() f) async {
    final messenger = ScaffoldMessenger.of(context);
    try {
      await f();
    } catch (e) {
      messenger.showSnackBar(SnackBar(content: Text(errorText(e))));
    }
  }

  static const _receiveOnly =
      'This folder is Receive only on this phone, so files added here would '
      'not be sent. Change it in the folder\'s settings first.';

  Future<void> _add() async {
    final messenger = ScaffoldMessenger.of(context);
    var from = PickFrom.files;
    if (widget.c.host.isPhone) {
      // Before a photo is taken, not after.
      if (widget.folder.direction == SyncDirection.receiveOnly) {
        messenger.showSnackBar(const SnackBar(content: Text(_receiveOnly)));
        return;
      }
      final chosen = await showAddFiles(context, onNewFolder: _newFolder);
      if (chosen == null) return;
      from = chosen;
    }
    try {
      final line = await widget.c.addFiles(widget.folder, _dir, from: from);
      if (line == null) return;
      messenger.showSnackBar(SnackBar(content: Text(line)));
      await _refresh();
    } catch (e) {
      messenger.showSnackBar(SnackBar(content: Text(errorText(e))));
    }
  }

  Future<void> _newFolder() async {
    final messenger = ScaffoldMessenger.of(context);
    final made = await askNewFolder(context, widget.c, widget.folder, _dir);
    if (made == null) return;
    messenger.showSnackBar(SnackBar(content: Text(madeText(made))));
    if (mounted) await _refresh();
  }

  Future<void> _rename(FileInfo f) async {
    final messenger = ScaffoldMessenger.of(context);
    String? name;
    final done = await askName(
      context,
      title: f.isDir ? 'Rename folder' : 'Rename file',
      button: 'Rename',
      name: f.name,
      isDir: f.isDir,
      save: (typed) async {
        name = typed.trim();
        await widget.c.app.renameItem(
          folderId: widget.folder.id,
          path: f.path,
          name: typed,
        );
      },
    );
    if (!done) return;
    if (name != f.name) {
      messenger.showSnackBar(
        SnackBar(content: Text('Renamed ${f.name} to $name.')),
      );
    }
    if (!mounted) return;
    if (_picking) _unpick();
    await _refresh();
  }

  Future<void> _move(List<FileInfo> files) async {
    final to = await Navigator.push<String>(
      context,
      MaterialPageRoute(
        builder: (_) => MovePage(
          c: widget.c,
          folder: widget.folder,
          files: files,
          start: _dir,
        ),
      ),
    );
    // Also after a cancel: a folder may have been made there.
    if (!mounted) return;
    if (to == null) return _refresh();
    await _change(() async {
      final r = await widget.c.app.moveItems(
        folderId: widget.folder.id,
        paths: [for (final f in files) f.path],
        dir: to,
      );
      return movedText(files, r, to.isEmpty ? widget.folder.name : to);
    });
  }

  Future<bool> _confirm(String title, String body, String button) async {
    final yes = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(title),
        content: Text(body),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            key: const Key('files-confirm'),
            onPressed: () => Navigator.pop(context, true),
            child: Text(button),
          ),
        ],
      ),
    );
    return yes == true && mounted;
  }

  bool _canPick(FileInfo f) => _hasMenu(f) && !_removing.contains(f.path);

  void _pick(Iterable<FileInfo> files) =>
      _picked.addAll({for (final f in files.where(_canPick)) f.path: f});

  void _unpick() => setState(_picked.clear);

  void _toggle(FileInfo f) {
    _anchor = f.path;
    setState(() {
      if (_picked.remove(f.path) == null) _pick([f]);
    });
  }

  /// A Shift click: everything from the last item picked to [f].
  void _pickTo(FileInfo f) {
    final from = items.indexWhere((x) => x.path == _anchor);
    if (from < 0) return _toggle(f);
    final to = items.indexOf(f);
    final range = items.sublist(math.min(from, to), math.max(from, to) + 1);
    setState(() => _pick(range));
  }

  /// Pick everything listed, also what has not scrolled into view yet.
  Future<void> _pickAll() async {
    if (_pickingAll) return;
    final list = _list;
    final picking = _picking;
    // The user ended the selection meanwhile, or asked for another list.
    bool stale() => !mounted || list != _list || (picking && !_picking);
    setState(() => _pickingAll = true);
    while (!stale() && !done && error == null) {
      await _more(limit: 1000);
    }
    if (!mounted) return;
    setState(() {
      _pickingAll = false;
      if (!stale() && done) _pick(items);
    });
  }

  void _tap(FileInfo f) {
    final keys = HardwareKeyboard.instance;
    if (keys.isShiftPressed) {
      _pickTo(f);
    } else if (_picking || keys.isControlPressed || keys.isMetaPressed) {
      _toggle(f);
    } else {
      _openItem(f);
    }
  }

  /// Ctrl+A, Escape, Delete and F2, unless a dialog, a menu or another page is
  /// on top, or the user is typing.
  bool _key(KeyEvent e) {
    if (e is! KeyDownEvent || !(ModalRoute.of(context)?.isCurrent ?? true)) {
      return false;
    }
    final at = FocusManager.instance.primaryFocus?.context;
    if (at?.findAncestorStateOfType<EditableTextState>() != null) return false;
    final keys = HardwareKeyboard.instance;
    if (e.logicalKey == LogicalKeyboardKey.keyA &&
        (keys.isControlPressed || keys.isMetaPressed)) {
      _pickAll();
    } else if (_picking && e.logicalKey == LogicalKeyboardKey.escape) {
      _unpick();
    } else if (_picking && e.logicalKey == LogicalKeyboardKey.delete) {
      _delete([..._picked.values]);
    } else if (_picked.length == 1 &&
        _picked.values.single.local &&
        e.logicalKey == LogicalKeyboardKey.f2) {
      _rename(_picked.values.single);
    } else {
      return false;
    }
    return true;
  }

  /// Why the picked files cannot be shared, if so.
  String? _shareProblem(List<FileInfo> files) => files.any((f) => f.isDir)
      ? 'A folder cannot be shared. Select files only.'
      : files.any((f) => !f.local)
      ? 'Some of these files are not on this device. Download them first.'
      : files.length > shareLimit
      ? 'Share up to $shareLimit files at a time.'
      : null;

  void _share(List<FileInfo> files) {
    final problem = _shareProblem(files);
    if (problem != null) {
      ScaffoldMessenger.of(context)
          .showSnackBar(SnackBar(content: Text(problem)));
      return;
    }
    _os(
      () => widget.c.host.share(widget.folder.location, [
        for (final f in files) f.path,
      ]),
    );
  }

  /// Up to a directory above. On a phone each level is a page of its own,
  /// with the one above it below in the stack.
  void _goUp(int levels) {
    if (_onePage) {
      final parts = _dir.split('/');
      _go(parts.take(parts.length - levels).join('/'));
    } else {
      Navigator.popUntil(context, (route) => route.isFirst || levels-- == 0);
    }
  }

  /// Run [change], say how it went, and show the list as it is then. Ends
  /// the selection, which comes back if [change] is refused.
  Future<void> _change(Future<String> Function() change) async {
    final messenger = ScaffoldMessenger.of(context);
    final picked = {..._picked.keys};
    _unpick();
    String line;
    try {
      line = await change();
    } catch (e) {
      line = errorText(e);
      if (mounted && !_picking) {
        setState(() => _pick(items.where((f) => picked.contains(f.path))));
      }
    }
    messenger.showSnackBar(SnackBar(content: Text(line)));
    if (mounted) await _refresh();
  }

  Future<void> _delete(List<FileInfo> files) async {
    final what = itemsText(files);
    if (!await _confirm(
      'Delete $what everywhere?',
      deleteText(_folder, files),
      'Delete',
    )) {
      return;
    }
    await _change(() async {
      await widget.c.app.deleteFiles(
        folderId: widget.folder.id,
        paths: [for (final f in files) f.path],
      );
      if (files.every((f) => f.empty)) return 'Deleted $what.';
      return files.length == 1
          ? 'Deleted $what. It is in History.'
          : 'Deleted $what. They are in History.';
    });
  }

  Future<void> _remove(List<FileInfo> files) async {
    final paths = [for (final f in files) f.path];
    if (paths.any(_removing.contains)) return;
    if (!await _confirm(
      'Remove ${itemsText(files)} from this device?',
      removeText(files),
      'Remove',
    )) {
      return;
    }
    setState(() => _removing.addAll(paths));
    await _change(() async {
      try {
        final r = await widget.c.app.removeHere(
          folderId: widget.folder.id,
          paths: paths,
        );
        return removedText(files, r);
      } finally {
        if (mounted) setState(() => _removing.removeAll(paths));
      }
    });
  }

  Future<void> _download(List<FileInfo> files) => _change(() async {
    await widget.c.app.downloadHere(
      folderId: widget.folder.id,
      paths: [for (final f in files) f.path],
    );
    final waits = _folder.peers.any((p) => p.connected)
        ? ''
        : ' once another device is connected';
    return 'Downloading ${itemsText(files)}$waits.';
  });

  void _openItem(FileInfo f) {
    if (f.removed && !f.isDir) {
      _download([f]);
      return;
    }
    if (!f.local) return;
    if (f.isDir && _onePage) {
      _go(f.path);
    } else if (f.isDir) {
      Navigator.push(
        context,
        MaterialPageRoute(
          builder: (_) =>
              FilesPage(c: widget.c, folder: widget.folder, dir: f.path),
        ),
      );
    } else {
      final view = f.local ? viewOf(f.path) : null;
      if (view == null) {
        _os(
          () => widget.c.host.open(widget.folder.location, f.path, dir: false),
        );
        return;
      }
      final photos = _photos(items);
      Navigator.push(
        context,
        MaterialPageRoute(
          builder: (_) => view == FileView.photo
              ? PhotoPage(
                  c: widget.c,
                  folder: widget.folder,
                  photos: photos,
                  start: photos.indexOf(f),
                  more: _photosAfter(items.length),
                )
              : TextPage(c: widget.c, folder: widget.folder, file: f),
        ),
      );
    }
  }

  static List<FileInfo> _photos(Iterable<FileInfo> from) => [
    for (final f in from)
      if (!f.isDir && f.local && viewOf(f.path) == FileView.photo) f,
  ];

  /// For swiping on past the first [seen] items: each call answers the
  /// photos listed since the last one, and loads a page if there is
  /// nothing new. Null after the last page, or if it cannot be read now.
  Future<List<FileInfo>?> Function() _photosAfter(int seen) => () async {
    if (!mounted) return null;
    if (seen == items.length) {
      if (done || error != null) return null;
      await _more();
      if (error != null) return null;
    }
    final got = _photos(items.skip(seen));
    seen = items.length;
    return got;
  };

  void _act(FileInfo f, _Act act) {
    final host = widget.c.host;
    final at = widget.folder.location;
    // Chosen from the bar's menu, for the one item picked.
    if (_picking) _unpick();
    switch (act) {
      case _Act.select:
        _toggle(f);
      case _Act.open:
        _openItem(f);
      case _Act.elsewhere:
        _os(() => host.open(at, f.path, dir: false));
      case _Act.share:
        _share([f]);
      case _Act.show:
        _os(() => host.showInFolder(at, f.path));
      case _Act.history:
        Navigator.push(
          context,
          MaterialPageRoute(
            builder: (_) =>
                HistoryPage(c: widget.c, folder: widget.folder, path: f.path),
          ),
        );
      case _Act.download:
        _download([f]);
      case _Act.rename:
        _rename(f);
      case _Act.move:
        _move([f]);
      case _Act.remove:
        _remove([f]);
      case _Act.delete:
        _delete([f]);
    }
  }

  @override
  Widget build(BuildContext context) {
    final title = _dir.isEmpty ? widget.folder.name : baseName(_dir);
    final manager = widget.c.host.isPhone ? 'Files app' : 'Explorer';
    final page = Scaffold(
      appBar: _picking
          ? _pickedBar()
          : ColumnAppBar(
              title: PageTitle(title, subtitle: 'Files'),
              actions: [
                // A phone's title bar has no room for two labelled buttons.
                if (widget.c.host.isPhone)
                  IconButton(
                    key: const Key('files-add'),
                    tooltip: 'Add files',
                    icon: const LineIcon(LinePaths.plus, size: 20),
                    onPressed: _add,
                  )
                else
                  Tooltip(
                    message: 'Make a folder in this one',
                    child: TextButton.icon(
                      key: const Key('files-new-folder'),
                      icon: const LineIcon(LinePaths.folderPlus, size: 20),
                      label: const Text('New folder'),
                      onPressed: _newFolder,
                    ),
                  ),
                if (!widget.c.host.isPhone)
                  Tooltip(
                    message: 'Copy files into this folder',
                    child: TextButton.icon(
                      key: const Key('files-add'),
                      icon: const LineIcon(LinePaths.plus, size: 20),
                      label: const Text('Add files'),
                      onPressed: _add,
                    ),
                  ),
                Tooltip(
                  message: 'Open this folder in the $manager',
                  child: TextButton.icon(
                    key: const Key('files-open-here'),
                    icon: const LineIcon(LinePaths.external, size: 20),
                    label: const Text('Open folder'),
                    onPressed: () => _os(
                      () => widget.c.host.open(
                        widget.folder.location,
                        _dir,
                        dir: true,
                      ),
                    ),
                  ),
                ),
                const SizedBox(width: Space.s),
              ],
            ),
      // Not in the body: messages would cover it there.
      bottomNavigationBar: EasedHeight(
        child: _picking
            ? PickBar(actions: _pickActions(manager))
            : const SizedBox(width: double.infinity),
      ),
      body: ListenableBuilder(
        listenable: widget.c,
        builder: (context, _) => LayoutBuilder(
          builder: (context, box) {
            final page = Space.page(box.maxWidth);
            final side = EdgeInsets.symmetric(horizontal: page.left);
            final list = CustomScrollView(
              // Another directory is another list, with a place of its own.
              key: ValueKey(_listed),
              controller: _scroll,
              slivers: [
                SliverPadding(
                  padding: page.copyWith(bottom: Space.s),
                  sliver: SliverToBoxAdapter(child: _tools()),
                ),
                SliverPadding(
                  padding: side,
                  sliver: SliverToBoxAdapter(
                    child: FadeTransition(opacity: _arrive, child: _head()),
                  ),
                ),
                SliverPadding(
                  padding: side,
                  sliver: SliverFadeTransition(
                    opacity: _arrive,
                    sliver: grid
                        ? _tiles(box.maxWidth - 2 * page.left, manager)
                        : SliverList.builder(
                            itemCount: items.length,
                            findChildIndexCallback: _indexOf,
                            itemBuilder: (context, i) =>
                                _row(items[i], manager),
                          ),
                  ),
                ),
                SliverPadding(
                  padding: side.copyWith(bottom: page.bottom),
                  // A sliver is built however far below the screen it is,
                  // so this one looks where it is.
                  sliver: SliverLayoutBuilder(
                    builder: (context, at) => SliverToBoxAdapter(
                      child: next == null
                          ? null
                          : _tail(near: at.remainingCacheExtent > 0),
                    ),
                  ),
                ),
              ],
            );
            return Column(
              children: [
                EasedHeight(
                  child: _dir.isEmpty
                      ? const SizedBox(width: double.infinity)
                      : Padding(
                          // The first name lines up with the list.
                          padding: side - const EdgeInsets.only(left: Space.s),
                          child: Crumbs(
                            top: widget.folder.name,
                            dir: _dir,
                            onUp: _goUp,
                          ),
                        ),
                ),
                Expanded(
                  child: KeyedSubtree(
                    key: const Key('files-list'),
                    child: list,
                  ),
                ),
              ],
            );
          },
        ),
      ),
    );
    final drop = DropArea(
      c: widget.c,
      folder: widget.folder,
      dir: _dir,
      child: page,
    );
    final tree = _tree;
    return PopScope(
      canPop: !_picking && (!_onePage || _dir.isEmpty),
      onPopInvokedWithResult: (popped, _) {
        if (popped) return;
        _picking ? _unpick() : _goUp(1);
      },
      child: tree == null
          ? drop
          : LayoutBuilder(
              builder: (context, box) => Row(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  if (box.maxWidth >= _treeFrom)
                    FolderTree(model: tree, onGo: _go),
                  // Keeps its state when the tree comes or goes.
                  Expanded(key: const ValueKey('files'), child: drop),
                ],
              ),
            ),
    );
  }

  /// The title bar while items are picked.
  ColumnAppBar _pickedBar() {
    final size = sizeOf(_picked.values);
    return ColumnAppBar(
      leading: IconButton(
        key: const Key('pick-end'),
        tooltip: 'Stop selecting',
        icon: const LineIcon(LinePaths.close),
        onPressed: _unpick,
      ),
      title: PageTitle(
        '${_picked.length} selected',
        subtitle: size == 0 ? null : sizeText(size),
      ),
      actions: [
        TextButton(
          key: const Key('pick-all'),
          onPressed: _pickingAll ? null : _pickAll,
          child: const Text('Select all'),
        ),
        const SizedBox(width: Space.s),
      ],
    );
  }

  List<PickAction> _pickActions(String manager) {
    final files = [..._picked.values];
    final here = [
      for (final f in files)
        if (f.local) f,
    ];
    final away = [
      for (final f in files)
        if (f.removed) f,
    ];
    final one = files.length == 1 ? files.single : null;
    // An empty folder is on this device only.
    final removable = [
      for (final f in here)
        if (!f.empty) f,
    ];
    return [
      if (widget.c.host.isPhone)
        (
          id: 'share',
          icon: LinePaths.share,
          label: 'Share',
          run: (_) => _share(files),
        ),
      if (away.isNotEmpty)
        (
          id: 'download',
          icon: LinePaths.arrowDown,
          label: 'Download to this device',
          run: (_) => _download(away),
        ),
      if (here.length == files.length)
        (
          id: 'move',
          icon: LinePaths.folder,
          label: 'Move',
          run: (_) => _move(files),
        ),
      if (removable.isNotEmpty)
        (
          id: 'remove',
          icon: LinePaths.cloud,
          label: 'Remove from this device',
          run: (_) => _remove(removable),
        ),
      (
        id: 'delete',
        icon: LinePaths.trash,
        label: 'Delete everywhere',
        run: (_) => _delete(files),
      ),
      // One removed folder has nothing more.
      if (one != null && (one.local || !one.isDir))
        (
          id: 'more',
          icon: LinePaths.more,
          label: 'More',
          run: (context) => _showMenu(
            context,
            _menuItems(one, manager, picked: true),
            (act) => _act(one, act),
          ),
        ),
    ];
  }

  Widget _tools() => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      SearchField(
        key: const Key('files-search'),
        hint: _dir.isEmpty
            ? 'Search this folder'
            : 'Search in ${baseName(_dir)}',
        onChanged: _type,
      ),
      const SizedBox(height: Space.s),
      Row(
        children: [
          PopupMenuButton<FileSort>(
            key: const Key('files-sort'),
            tooltip: 'Change the order',
            initialValue: sort,
            onSelected: (s) => _view(sort: s),
            itemBuilder: (context) => [
              for (final s in FileSort.values)
                PopupMenuItem(
                  key: Key('sort-${s.name}'),
                  value: s,
                  child: Text(sortText(s)),
                ),
            ],
            child: Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: Space.s,
                vertical: Space.m,
              ),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  const LineIcon(LinePaths.sort, size: 20),
                  const SizedBox(width: Space.s),
                  Text(
                    sortText(sort),
                    style: Theme.of(context).textTheme.labelLarge,
                  ),
                ],
              ),
            ),
          ),
          const Spacer(),
          IconButton(
            key: const Key('files-view'),
            tooltip: grid ? 'Show as a list' : 'Show as tiles',
            icon: LineIcon(grid ? LinePaths.rows : LinePaths.grid, size: 20),
            onPressed: () => _view(grid: !grid),
          ),
        ],
      ),
    ],
  );

  Widget _row(FileInfo f, String manager) => _eased(
    f,
    child: EasedHeight(
      child: _FileRow(
        f: f,
        preview: _preview(f, large: false),
        where: _where(f),
        manager: manager,
        removing: _removing.contains(f.path),
        picked: _picking ? _picked.containsKey(f.path) : null,
        onTap: () => _tap(f),
        onHold: () => _toggle(f),
        onAct: (a) => _act(f, a),
      ),
    ),
  );

  Widget _eased(FileInfo f, {Offset? cell, required Widget child}) => EasedItem(
    key: ValueKey(f.path),
    isNew: _fresh.contains(f.path),
    leaving: _leaving.contains(f.path),
    cell: cell,
    child: child,
  );

  /// Lets an item keep its state, a ring or an animation, when it moves.
  int? _indexOf(Key key) {
    final path = (key as ValueKey<String>).value;
    final i = items.indexWhere((f) => f.path == path);
    return i < 0 ? null : i;
  }

  Widget _tiles(double width, String manager) {
    const gap = Space.m;
    final columns = math.max(2, (width / 150).ceil());
    final side = (width - gap * (columns - 1)) / columns;
    final height =
        side + _FileTile.captionHeight(MediaQuery.textScalerOf(context));
    return SliverGrid.builder(
      itemCount: items.length,
      gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
        crossAxisCount: columns,
        crossAxisSpacing: gap,
        mainAxisSpacing: gap,
        mainAxisExtent: height,
      ),
      findChildIndexCallback: _indexOf,
      itemBuilder: (context, i) {
        final f = items[i];
        return _eased(
          f,
          cell: Offset(
            i % columns * (side + gap),
            i ~/ columns * (height + gap),
          ),
          child: _FileTile(
            f: f,
            side: side,
            preview: _preview(f, large: true),
            where: _where(f),
            manager: manager,
            removing: _removing.contains(f.path),
            picked: _picking ? _picked.containsKey(f.path) : null,
            onTap: () => _tap(f),
            // On a PC's touch screen a long press is a right click.
            onHold: widget.c.host.isPhone || _picking ? () => _toggle(f) : null,
            onAct: (a) => _act(f, a),
          ),
        );
      },
    );
  }

  Widget _preview(FileInfo f, {required bool large}) => FilePreview(
    host: widget.c.host,
    location: widget.folder.location,
    file: f,
    large: large,
    moving: _moving,
  );

  /// Files can come in now, so the rings turn.
  bool get _moving {
    final f = _folder;
    return !f.paused && f.waiting.isEmpty && f.peers.any((p) => p.connected);
  }

  /// In search results, the subfolder a file is in; null if it is in the
  /// one shown.
  String? _where(FileInfo f) {
    if (search.isEmpty) return null;
    final below = _dir.isEmpty ? 0 : _dir.length + 1;
    final slash = f.path.lastIndexOf('/');
    return slash < below ? null : f.path.substring(below, slash);
  }

  /// The end of what is loaded: fetch the next page once this is [near] the
  /// screen, unless the last try failed (the error shows at the top).
  Widget _tail({required bool near}) {
    // Room to scroll to.
    if (!near) return const SizedBox(height: 2 * Space.xl);
    if (error != null) {
      return Center(
        child: TextButton(
          key: const Key('files-retry'),
          onPressed: () {
            setState(() => error = null);
            _more();
          },
          child: const Text('Try again'),
        ),
      );
    }
    WidgetsBinding.instance.addPostFrameCallback((_) => _more());
    return const LoadingBar();
  }

  Widget _head() {
    if (error != null) {
      return Padding(
        padding: const EdgeInsets.only(bottom: Space.l),
        child: Note(danger: true, child: Text(error!)),
      );
    }
    if (!started) {
      return items.isEmpty && _listed == _dir
          ? const LoadingBar()
          : const SizedBox.shrink();
    }
    if (items.isEmpty) {
      return EmptyHint(
        search.isNotEmpty
            ? 'No file here matches "$search".'
            : _dir.isEmpty
            ? 'Nothing here yet. Files show up once the folder is scanned '
                  'or synced.'
            : 'This folder is empty. Your other devices get it with its first '
                  'file.',
      );
    }
    return const SizedBox.shrink();
  }
}

enum _Act {
  select,
  open,
  elsewhere,
  share,
  show,
  history,
  download,
  rename,
  move,
  remove,
  delete,
}

/// What a file's row or tile says when something is not as elsewhere.
String? _notice(FileInfo f, {required bool removing}) => removing
    ? 'Removing...'
    : f.removed
    ? (f.isDir ? 'Not all on this device' : 'Not on this device')
    : !f.local
    // A tile has no room for more.
    ? (f.percent == null
          ? 'On its way'
          : '${f.percent}% of ${sizeText(f.size)}')
    : f.empty
    ? 'Empty'
    : incomingText(f) ?? (f.notSent ? 'Changed here, not sent' : null);

class _FileRow extends StatelessWidget {
  const _FileRow({
    required this.f,
    required this.preview,
    required this.where,
    required this.manager,
    required this.removing,
    required this.picked,
    required this.onTap,
    required this.onHold,
    required this.onAct,
  });

  final FileInfo f;
  final bool removing;

  /// Null while nothing is picked.
  final bool? picked;
  final VoidCallback onHold;
  final Widget preview;
  final String? where;
  final String manager;
  final VoidCallback onTap;
  final ValueChanged<_Act> onAct;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final colors = MaxColors.of(context);
    final incoming = incomingText(f);
    return Column(
      children: [
        _PickTint(
          picked: picked,
          child: InkWell(
            key: Key('file-${f.path}'),
            borderRadius: BorderRadius.circular(Radii.field),
            onTap: onTap,
            onLongPress: onHold,
            child: Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: Space.s,
                vertical: Space.s,
              ),
              child: Row(
                children: [
                  SizedBox.square(dimension: 40, child: preview),
                  const SizedBox(width: Space.m),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          f.name,
                          style: text.titleSmall,
                          overflow: TextOverflow.ellipsis,
                        ),
                        if (where != null)
                          Text('in $where', style: text.bodySmall),
                        if (!f.isDir && (f.local || f.removed))
                          Text(fileMeta(f), style: text.bodySmall),
                        if (removing || (f.isDir && f.removed))
                          Text(
                            _notice(f, removing: removing)!,
                            style: text.bodySmall,
                          ),
                        if (f.empty)
                          Text(
                            'Empty, only on this device',
                            style: text.bodySmall,
                          ),
                        if (f.notSent)
                          Text('Changed here, not sent', style: text.bodySmall),
                        if (incoming != null)
                          Text(
                            incoming,
                            style: text.bodySmall!.copyWith(color: colors.ink),
                          ),
                      ],
                    ),
                  ),
                  if (_hasMenu(f))
                    picked == null
                        ? _Menu(f: f, manager: manager, onAct: onAct)
                        // As wide as the menu's button, so no text moves.
                        : SizedBox.square(
                            dimension: 48,
                            child: Center(child: PickMark(picked: picked!)),
                          ),
                ],
              ),
            ),
          ),
        ),
        const Divider(),
      ],
    );
  }
}

/// A file or folder of the grid. Its menu opens on a long press or a
/// right click: a button would hide a third of a phone's tile.
class _FileTile extends StatelessWidget {
  const _FileTile({
    required this.f,
    required this.side,
    required this.preview,
    required this.where,
    required this.manager,
    required this.removing,
    required this.picked,
    required this.onTap,
    required this.onHold,
    required this.onAct,
  });

  final FileInfo f;
  final bool removing;

  /// Null while nothing is picked.
  final bool? picked;

  /// Null opens the menu.
  final VoidCallback? onHold;
  final double side;
  final Widget preview;
  final String? where;
  final String manager;
  final VoidCallback onTap;
  final ValueChanged<_Act> onAct;

  /// Room for the two lines under the picture.
  static double captionHeight(TextScaler scale) =>
      Space.xs + (scale.scale(13) + scale.scale(12)) * 1.5;

  void _menu(BuildContext context, [Offset? at]) {
    if (!_hasMenu(f) || picked != null) return;
    _showMenu(context, _menuItems(f, manager), onAct, at: at);
  }

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final second =
        _notice(f, removing: removing) ??
        where ??
        (f.isDir ? 'Folder' : sizeText(f.size));
    final chosen = picked ?? false;
    return Tooltip(
      message: f.isDir ? f.name : '${f.name}\n${fileMeta(f)}',
      // A long press is the menu's.
      triggerMode: TooltipTriggerMode.manual,
      child: InkWell(
        key: Key('file-${f.path}'),
        borderRadius: BorderRadius.circular(Radii.field),
        onTap: onTap,
        onLongPress: onHold ?? () => _menu(context),
        onSecondaryTapUp: (d) => _menu(context, d.globalPosition),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox.square(
              dimension: side,
              child: _PickTint(
                picked: picked,
                child: Stack(
                  fit: StackFit.expand,
                  children: [
                    AnimatedScale(
                      scale: chosen ? 0.88 : 1,
                      duration: Motion.of(context, Motion.exit),
                      curve: Motion.curve,
                      child: preview,
                    ),
                    if (picked != null && _hasMenu(f))
                      Positioned(
                        top: Space.s,
                        right: Space.s,
                        child: PickMark(picked: chosen),
                      ),
                  ],
                ),
              ),
            ),
            const SizedBox(height: Space.xs),
            Text(
              f.name,
              style: text.labelMedium!.copyWith(height: 1.4),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
            Text(
              second,
              style: text.labelSmall!.copyWith(height: 1.4),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
          ],
        ),
      ),
    );
  }
}

/// Marks a picked item, also for a screen reader.
class _PickTint extends StatelessWidget {
  const _PickTint({required this.picked, required this.child});

  /// Null while nothing is picked.
  final bool? picked;
  final Widget child;

  @override
  Widget build(BuildContext context) => Semantics(
    selected: picked,
    child: AnimatedContainer(
      duration: Motion.of(context, Motion.exit),
      decoration: BoxDecoration(
        color: MaxColors.of(context).accentSoft
            .withValues(alpha: picked ?? false ? null : 0),
        borderRadius: BorderRadius.circular(Radii.field),
      ),
      child: child,
    ),
  );
}

/// All but a file on its way here.
bool _hasMenu(FileInfo f) => f.local || f.removed;

/// Show [items] at [at], or over the middle of what [context] belongs to.
Future<void> _showMenu(
  BuildContext context,
  List<PopupMenuEntry<_Act>> items,
  ValueChanged<_Act> onAct, {
  Offset? at,
}) async {
  final box = context.findRenderObject()! as RenderBox;
  final screen =
      Navigator.of(context).overlay!.context.findRenderObject()! as RenderBox;
  final spot = at ?? box.localToGlobal(box.size.center(Offset.zero));
  final act = await showMenu<_Act>(
    context: context,
    position: RelativeRect.fromRect(
      spot & Size.zero,
      Offset.zero & screen.size,
    ),
    items: items,
  );
  if (act != null) onAct(act);
}

/// [picked]: only what the bar for picked items does not have.
List<PopupMenuEntry<_Act>> _menuItems(
  FileInfo f,
  String manager, {
  bool picked = false,
}) => [
  if (!f.isDir && f.local) ..._fileItems(f, manager, picked: picked),
  if (!f.isDir)
    PopupMenuItem(
      key: Key('file-history-${f.path}'),
      value: _Act.history,
      child: const Text('History'),
    ),
  if (f.local)
    PopupMenuItem(
      key: Key('rename-${f.path}'),
      value: _Act.rename,
      child: const Text('Rename'),
    ),
  if (!picked) ..._barItems(f),
];

List<PopupMenuEntry<_Act>> _barItems(FileInfo f) => [
  PopupMenuItem(
    key: Key('select-${f.path}'),
    value: _Act.select,
    child: const Text('Select'),
  ),
  if (f.removed)
    PopupMenuItem(
      key: Key('download-${f.path}'),
      value: _Act.download,
      child: const Text('Download to this device'),
    ),
  if (f.local)
    PopupMenuItem(
      key: Key('move-${f.path}'),
      value: _Act.move,
      child: const Text('Move to...'),
    ),
  if (f.local && !f.empty)
    PopupMenuItem(
      key: Key('remove-${f.path}'),
      value: _Act.remove,
      child: const Text('Remove from this device'),
    ),
  PopupMenuItem(
    key: Key('delete-${f.path}'),
    value: _Act.delete,
    child: const Text('Delete everywhere'),
  ),
];

/// What needs the file's bytes here.
List<PopupMenuEntry<_Act>> _fileItems(
  FileInfo f,
  String manager, {
  required bool picked,
}) => [
  PopupMenuItem(
    key: Key('open-${f.path}'),
    value: _Act.open,
    child: const Text('Open'),
  ),
  if (viewOf(f.path) != null)
    PopupMenuItem(
      key: Key('elsewhere-${f.path}'),
      value: _Act.elsewhere,
      child: const Text('Open in another app'),
    ),
  if (manager != 'Explorer' && !picked)
    PopupMenuItem(
      key: Key('share-${f.path}'),
      value: _Act.share,
      child: const Text('Share'),
    ),
  PopupMenuItem(
    key: Key('show-${f.path}'),
    value: _Act.show,
    child: Text(
      manager == 'Explorer' ? 'Show in Explorer' : 'Show in Files app',
    ),
  ),
];

class _Menu extends StatelessWidget {
  const _Menu({required this.f, required this.manager, required this.onAct});

  final FileInfo f;
  final String manager;
  final ValueChanged<_Act> onAct;

  @override
  Widget build(BuildContext context) => PopupMenuButton<_Act>(
    key: Key('menu-${f.path}'),
    tooltip: 'More for ${f.name}',
    icon: const LineIcon(LinePaths.more, size: 20),
    onSelected: onAct,
    itemBuilder: (context) => _menuItems(f, manager),
  );
}
