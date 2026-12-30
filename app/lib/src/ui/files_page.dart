import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart' show listEquals;
import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../host.dart';
import '../rust/api/app.dart';
import '../words.dart';
import 'add_files_sheet.dart';
import 'drop_area.dart';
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

/// One directory of a synced folder as the index knows it: subfolders
/// first, then files. Photos and text open here (D40), the rest in their
/// default app; a file's menu shows it in Explorer (or the Files app) or
/// opens its history. A subfolder opens as a new page, so Back goes up a
/// level. A search lists the matching files at any depth below, in the
/// same order and look (D39).
///
/// Add files copies picked files into the directory shown (D34), and so
/// does dropping them on the page (D46). The menu deletes on every device,
/// or removes from this one only (D47). Still not a file manager: no
/// rename or move here (D24).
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

  /// Folder-relative, with `/`; '' for the folder's top.
  final String dir;

  @override
  State<FilesPage> createState() => _FilesPageState();
}

class _FilesPageState extends State<FilesPage> {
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

  bool get done => started && next == null;

  bool get grid => widget.c.settings.filesGrid;

  @override
  void initState() {
    super.initState();
    widget.c.addListener(_changed);
    widget.c.looks.addListener(_changed);
    _more();
  }

  @override
  void dispose() {
    widget.c.removeListener(_changed);
    widget.c.looks.removeListener(_changed);
    _typing?.cancel();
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

  Future<FileListing> _ask(String? cursor) => widget.c.app.listFiles(
    folderId: widget.folder.id,
    dir: widget.dir,
    sort: sort,
    search: search,
    cursor: cursor,
    limit: filesPageSize,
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
        final page = await _ask(at);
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

  /// The next page. Asked again meanwhile, it is still the same one.
  Future<void> _more() async {
    if (loading) return _fetching;
    if (!done) await (_fetching = _fetch());
  }

  Future<void> _fetch() async {
    final list = _list;
    final first = !started;
    if (first) _seen = _mark;
    setState(() => loading = true);
    try {
      final page = await _ask(next);
      if (!mounted || list != _list) return;
      setState(() {
        if (first) items.clear();
        items.addAll(page.items);
        next = page.next;
        started = true;
        error = null;
      });
    } catch (e) {
      if (mounted && list == _list) setState(() => error = errorText(e));
    } finally {
      if (mounted && list == _list) setState(() => loading = false);
    }
  }

  /// List again from the start. What shows stays until the answer comes.
  Future<void> _reload() async {
    _list++;
    setState(() {
      next = null;
      started = false;
      loading = false;
      error = null;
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
      final chosen = await showAddFiles(context);
      if (chosen == null) return;
      from = chosen;
    }
    try {
      final line = await widget.c.addFiles(
        widget.folder,
        widget.dir,
        from: from,
      );
      if (line == null) return;
      messenger.showSnackBar(SnackBar(content: Text(line)));
      await _follow();
    } catch (e) {
      messenger.showSnackBar(SnackBar(content: Text(errorText(e))));
    }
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

  /// Run [change], say how it went, and show the list as it is then.
  Future<void> _change(Future<String> Function() change) async {
    final messenger = ScaffoldMessenger.of(context);
    String line;
    try {
      line = await change();
    } catch (e) {
      line = errorText(e);
    }
    messenger.showSnackBar(SnackBar(content: Text(line)));
    if (mounted) await _follow();
  }

  Future<void> _delete(FileInfo f) async {
    if (!await _confirm(
      'Delete ${f.name} everywhere?',
      deleteText(_folder, f),
      'Delete',
    )) {
      return;
    }
    await _change(() async {
      await widget.c.app.deleteFiles(
        folderId: widget.folder.id,
        paths: [f.path],
      );
      return 'Deleted ${f.name}. It is in History.';
    });
  }

  Future<void> _remove(FileInfo f) async {
    if (_removing.contains(f.path)) return;
    if (!await _confirm(
      'Remove ${f.name} from this device?',
      removeText(f),
      'Remove',
    )) {
      return;
    }
    setState(() => _removing.add(f.path));
    await _change(() async {
      try {
        final r = await widget.c.app.removeHere(
          folderId: widget.folder.id,
          paths: [f.path],
        );
        return removedText(f, r);
      } finally {
        if (mounted) setState(() => _removing.remove(f.path));
      }
    });
  }

  Future<void> _download(FileInfo f) => _change(() async {
    await widget.c.app.downloadHere(
      folderId: widget.folder.id,
      paths: [f.path],
    );
    final waits = _folder.peers.any((p) => p.connected)
        ? ''
        : ' once another device is connected';
    return 'Downloading ${f.name}$waits.';
  });

  void _openItem(FileInfo f) {
    if (f.removed && !f.isDir) {
      _download(f);
      return;
    }
    if (!f.local) return;
    if (f.isDir) {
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
    switch (act) {
      case _Act.open:
        _openItem(f);
      case _Act.elsewhere:
        _os(() => host.open(at, f.path, dir: false));
      case _Act.share:
        _os(() => host.share(at, f.path));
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
        _download(f);
      case _Act.remove:
        _remove(f);
      case _Act.delete:
        _delete(f);
    }
  }

  @override
  Widget build(BuildContext context) {
    final title = widget.dir.isEmpty
        ? widget.folder.name
        : baseName(widget.dir);
    final where = widget.dir.isEmpty
        ? 'Files'
        : '${widget.folder.name}/${widget.dir}';
    final manager = widget.c.host.isPhone ? 'Files app' : 'Explorer';
    final page = Scaffold(
      appBar: ColumnAppBar(
        title: PageTitle(title, subtitle: where),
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
                  widget.dir,
                  dir: true,
                ),
              ),
            ),
          ),
          const SizedBox(width: Space.s),
        ],
      ),
      body: ListenableBuilder(
        listenable: widget.c,
        builder: (context, _) => LayoutBuilder(
          builder: (context, box) {
            final page = Space.page(box.maxWidth);
            final side = EdgeInsets.symmetric(horizontal: page.left);
            return CustomScrollView(
              slivers: [
                SliverPadding(
                  padding: page.copyWith(bottom: Space.s),
                  sliver: SliverToBoxAdapter(child: _tools()),
                ),
                SliverPadding(
                  padding: side,
                  sliver: SliverToBoxAdapter(child: _head()),
                ),
                SliverPadding(
                  padding: side,
                  sliver: grid
                      ? _tiles(box.maxWidth - 2 * page.left, manager)
                      : SliverList.builder(
                          itemCount: items.length,
                          findChildIndexCallback: _indexOf,
                          itemBuilder: (context, i) => _row(items[i], manager),
                        ),
                ),
                SliverPadding(
                  padding: side.copyWith(bottom: page.bottom),
                  // Built only once it is about to show.
                  sliver: SliverList.builder(
                    itemCount: next == null ? 0 : 1,
                    itemBuilder: (context, _) => _tail(),
                  ),
                ),
              ],
            );
          },
        ),
      ),
    );
    return DropArea(
      c: widget.c,
      folder: widget.folder,
      dir: widget.dir,
      child: page,
    );
  }

  Widget _tools() => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      SearchField(
        key: const Key('files-search'),
        hint: widget.dir.isEmpty
            ? 'Search this folder'
            : 'Search in ${baseName(widget.dir)}',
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
        onTap: () => _openItem(f),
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
            onTap: () => _openItem(f),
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
    final below = widget.dir.isEmpty ? 0 : widget.dir.length + 1;
    final slash = f.path.lastIndexOf('/');
    return slash < below ? null : f.path.substring(below, slash);
  }

  /// The end of what is loaded: fetch the next page, unless the last try
  /// failed (the error shows at the top).
  Widget _tail() {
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
      return items.isEmpty ? const LoadingBar() : const SizedBox.shrink();
    }
    if (items.isEmpty) {
      return EmptyHint(
        search.isNotEmpty
            ? 'No file here matches "$search".'
            : widget.dir.isEmpty
            ? 'Nothing here yet. Files show up once the folder is scanned '
                  'or synced.'
            : 'This folder is empty.',
      );
    }
    return const SizedBox.shrink();
  }
}

enum _Act { open, elsewhere, share, show, history, download, remove, delete }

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
    : incomingText(f) ?? (f.notSent ? 'Changed here, not sent' : null);

class _FileRow extends StatelessWidget {
  const _FileRow({
    required this.f,
    required this.preview,
    required this.where,
    required this.manager,
    required this.removing,
    required this.onTap,
    required this.onAct,
  });

  final FileInfo f;
  final bool removing;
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
        InkWell(
          key: Key('file-${f.path}'),
          borderRadius: BorderRadius.circular(Radii.field),
          onTap: onTap,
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
                if (_hasMenu(f)) _Menu(f: f, manager: manager, onAct: onAct),
              ],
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
    required this.onTap,
    required this.onAct,
  });

  final FileInfo f;
  final bool removing;
  final double side;
  final Widget preview;
  final String? where;
  final String manager;
  final VoidCallback onTap;
  final ValueChanged<_Act> onAct;

  /// Room for the two lines under the picture.
  static double captionHeight(TextScaler scale) =>
      Space.xs + (scale.scale(13) + scale.scale(12)) * 1.5;

  Future<void> _menu(BuildContext context, Offset? at) async {
    if (!_hasMenu(f)) return;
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
      items: _menuItems(f, manager),
    );
    if (act != null) onAct(act);
  }

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final second =
        _notice(f, removing: removing) ??
        where ??
        (f.isDir ? 'Folder' : sizeText(f.size));
    return Tooltip(
      message: f.isDir ? f.name : '${f.name}\n${fileMeta(f)}',
      // A long press is the menu's.
      triggerMode: TooltipTriggerMode.manual,
      child: InkWell(
        key: Key('file-${f.path}'),
        borderRadius: BorderRadius.circular(Radii.field),
        onTap: onTap,
        onLongPress: () => _menu(context, null),
        onSecondaryTapUp: (d) => _menu(context, d.globalPosition),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox.square(dimension: side, child: preview),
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

/// All but a file on its way here.
bool _hasMenu(FileInfo f) => f.local || f.removed;

List<PopupMenuEntry<_Act>> _menuItems(FileInfo f, String manager) => [
  if (!f.isDir && f.local) ..._fileItems(f, manager),
  if (!f.isDir)
    PopupMenuItem(
      key: Key('file-history-${f.path}'),
      value: _Act.history,
      child: const Text('History'),
    ),
  if (f.removed)
    PopupMenuItem(
      key: Key('download-${f.path}'),
      value: _Act.download,
      child: const Text('Download to this device'),
    ),
  if (f.local)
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
List<PopupMenuEntry<_Act>> _fileItems(FileInfo f, String manager) => [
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
  if (manager != 'Explorer')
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
