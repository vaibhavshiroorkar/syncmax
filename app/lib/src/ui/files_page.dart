import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../rust/api/app.dart';
import '../words.dart';
import 'history_page.dart';
import 'line_icon.dart';
import 'parts.dart';
import 'theme.dart';

/// How many items one call asks Rust for. A folder may hold a million
/// files, so the list loads a page at a time as it scrolls (D24).
const filesPageSize = 200;

/// One directory of a synced folder as the index knows it: subfolders
/// first, then files. A file opens in its default app; its menu shows it
/// in Explorer (or the Files app) or opens its history. A subfolder opens
/// as a new page, so Back goes up a level.
///
/// Add files copies picked files into the directory shown (D34). Still
/// not a file manager: no rename, move or delete here (D24). Download on
/// demand (M6) will add an action to files whose [FileInfo.local] is
/// false.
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

  bool get done => started && next == null;

  @override
  void initState() {
    super.initState();
    _more();
  }

  Future<void> _more() async {
    if (loading || done) return;
    setState(() => loading = true);
    try {
      final page = await widget.c.app.listFiles(
        folderId: widget.folder.id,
        dir: widget.dir,
        cursor: next,
        limit: filesPageSize,
      );
      if (!mounted) return;
      setState(() {
        items.addAll(page.items);
        next = page.next;
        started = true;
        error = null;
      });
    } catch (e) {
      if (mounted) setState(() => error = errorText(e));
    } finally {
      if (mounted) setState(() => loading = false);
    }
  }

  Future<void> _reload() async {
    if (loading) return;
    setState(() {
      items.clear();
      next = null;
      started = false;
    });
    await _more();
  }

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

  Future<void> _add() async {
    final messenger = ScaffoldMessenger.of(context);
    try {
      final line = await widget.c.addFiles(widget.folder, widget.dir);
      if (line == null) return;
      messenger.showSnackBar(SnackBar(content: Text(line)));
      await _reload();
    } catch (e) {
      messenger.showSnackBar(SnackBar(content: Text(errorText(e))));
    }
  }

  void _openItem(FileInfo f) {
    if (f.isDir) {
      Navigator.push(
        context,
        MaterialPageRoute(
          builder: (_) =>
              FilesPage(c: widget.c, folder: widget.folder, dir: f.path),
        ),
      );
    } else {
      _os(() => widget.c.host.open(widget.folder.location, f.path, dir: false));
    }
  }

  void _act(FileInfo f, _Act act) {
    final host = widget.c.host;
    final at = widget.folder.location;
    switch (act) {
      case _Act.open:
        _openItem(f);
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
    return Scaffold(
      appBar: ColumnAppBar(
        title: PageTitle(title, subtitle: where),
        actions: [
          IconButton(
            key: const Key('files-reload'),
            tooltip: 'Reload',
            icon: const LineIcon(LinePaths.refresh, size: 20),
            onPressed: _reload,
          ),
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
      body: LayoutBuilder(
        builder: (context, box) => ListView.builder(
          padding: Space.page(box.maxWidth),
          itemCount: _count,
          itemBuilder: (context, i) => _row(context, i, manager),
        ),
      ),
    );
  }

  /// A head row (error, loading or empty hint), the items, and a tail row
  /// that loads the next page when it is built.
  int get _count => 1 + items.length + (next != null ? 1 : 0);

  Widget _row(BuildContext context, int i, String manager) {
    if (i == 0) return _head();
    if (i <= items.length) {
      final f = items[i - 1];
      return _FileRow(
        f: f,
        manager: manager,
        onTap: () => _openItem(f),
        onAct: (a) => _act(f, a),
      );
    }
    // Scrolled to the end of what is loaded: fetch the next page, unless
    // the last try failed (the error shows at the top).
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
    if (!started) return const LoadingBar();
    if (items.isEmpty) {
      return EmptyHint(
        widget.dir.isEmpty
            ? 'Nothing here yet. Files show up once the folder is scanned '
                  'or synced.'
            : 'This folder is empty.',
      );
    }
    return const SizedBox.shrink();
  }
}

enum _Act { open, show, history }

class _FileRow extends StatelessWidget {
  const _FileRow({
    required this.f,
    required this.manager,
    required this.onTap,
    required this.onAct,
  });

  final FileInfo f;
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
              vertical: Space.m,
            ),
            child: Row(
              children: [
                LineIcon(
                  f.isDir ? LinePaths.folder : LinePaths.file,
                  size: 22,
                  semanticLabel: f.isDir ? 'Folder' : 'File',
                ),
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
                      if (!f.isDir) Text(fileMeta(f), style: text.bodySmall),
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
                if (f.isDir)
                  const LineIcon(LinePaths.chevronRight, size: 20)
                else
                  _Menu(f: f, manager: manager, onAct: onAct),
              ],
            ),
          ),
        ),
        const Divider(),
      ],
    );
  }
}

class _Menu extends StatelessWidget {
  const _Menu({required this.f, required this.manager, required this.onAct});

  final FileInfo f;
  final String manager;
  final ValueChanged<_Act> onAct;

  @override
  Widget build(BuildContext context) {
    return PopupMenuButton<_Act>(
      key: Key('menu-${f.path}'),
      tooltip: 'More for ${f.name}',
      icon: const LineIcon(LinePaths.more, size: 20),
      onSelected: onAct,
      itemBuilder: (context) => [
        PopupMenuItem(
          key: Key('open-${f.path}'),
          value: _Act.open,
          child: const Text('Open'),
        ),
        PopupMenuItem(
          key: Key('show-${f.path}'),
          value: _Act.show,
          child: Text(
            manager == 'Explorer' ? 'Show in Explorer' : 'Show in Files app',
          ),
        ),
        PopupMenuItem(
          key: Key('file-history-${f.path}'),
          value: _Act.history,
          child: const Text('History'),
        ),
      ],
    );
  }
}
