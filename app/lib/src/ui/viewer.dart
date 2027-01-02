// A synced file shown inside the app (D40): photos with zoom and swipe,
// text, and Markdown. Every other kind opens in its own app.

import 'dart:convert';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../host.dart';
import '../rust/api/app.dart';
import '../words.dart';
import 'details_sheet.dart';
import 'line_icon.dart';
import 'markdown_view.dart';
import 'parts.dart';
import 'theme.dart';
import 'thumbs.dart';

enum FileView { photo, text, markdown }

/// Read as they are. Not `html` or `csv`: their own apps show more.
final _textExtensions =
    ('txt text log json jsonl xml yaml yml toml ini cfg conf env properties '
            'srt vtt tex bib org rst diff patch sql gradle '
            'js mjs ts jsx tsx css scss vue py rs dart java kt kts c h cpp hpp '
            'cs go rb php swift lua r sh bash zsh ps1 bat cmd')
        .split(' ')
        .toSet();

/// How the app itself shows a file; null if another app has to.
FileView? viewOf(String path) {
  final extension = extensionOf(path);
  if (extension == 'md' || extension == 'markdown') return FileView.markdown;
  if (_textExtensions.contains(extension)) return FileView.text;
  // Flutter has no decoder for SVG.
  if (extension == 'svg') return null;
  return kindOf(path) == FileKind.photo ? FileView.photo : null;
}

/// Details, Share and "Open in another app", on the right of a viewer's title.
List<Widget> _actions(
  BuildContext context,
  AppController c,
  FolderInfo folder,
  FileInfo f,
) {
  Future<void> os(Future<void> Function() run) async {
    final messenger = ScaffoldMessenger.of(context);
    try {
      await run();
    } catch (e) {
      messenger.showSnackBar(SnackBar(content: Text(errorText(e))));
    }
  }

  return [
    IconButton(
      key: const Key('viewer-details'),
      tooltip: 'Details',
      icon: const LineIcon(LinePaths.info, size: 20),
      onPressed: () => showDetails(context, c, folder, f),
    ),
    if (c.host.isPhone)
      IconButton(
        key: const Key('viewer-share'),
        tooltip: 'Share',
        icon: const LineIcon(LinePaths.share, size: 20),
        onPressed: () => os(() => c.host.share(folder.location, [f.path])),
      ),
    IconButton(
      key: const Key('viewer-open'),
      tooltip: 'Open in another app',
      icon: const LineIcon(LinePaths.external, size: 20),
      onPressed: () =>
          os(() => c.host.open(folder.location, f.path, dir: false)),
    ),
    const SizedBox(width: Space.s),
  ];
}

/// The photos of a files list, one at a time, in the list's order.
class PhotoPage extends StatefulWidget {
  const PhotoPage({
    super.key,
    required this.c,
    required this.folder,
    required this.photos,
    required this.start,
    required this.more,
  });

  final AppController c;
  final FolderInfo folder;

  /// The ones listed so far, and which to show first.
  final List<FileInfo> photos;
  final int start;

  /// Loads another page of the list and answers the photos in it; null
  /// once the list is complete.
  final Future<List<FileInfo>?> Function() more;

  @override
  State<PhotoPage> createState() => _PhotoPageState();
}

class _PhotoPageState extends State<PhotoPage> {
  late final photos = [...widget.photos];
  late int at = widget.start;
  late final pages = PageController(initialPage: widget.start);

  bool bars = true;
  bool zoomed = false;
  int fingers = 0;
  bool _asking = false;
  bool _complete = false;

  @override
  void initState() {
    super.initState();
    // The list below redraws as it loads, which it cannot during a build.
    WidgetsBinding.instance.addPostFrameCallback((_) => _moreIfNear());
  }

  @override
  void dispose() {
    pages.dispose();
    super.dispose();
  }

  /// Get the next photos before the user reaches the last one. A list can
  /// hold long runs of other files, so one swipe asks for a few pages at
  /// most, and the next swipe goes on.
  Future<void> _moreIfNear() async {
    if (!mounted || _asking || _complete) return;
    _asking = true;
    for (var i = 0; i < 5 && at >= photos.length - 2; i++) {
      final got = await widget.more();
      if (!mounted) return;
      if (got == null) {
        _complete = true;
        break;
      }
      if (got.isNotEmpty) setState(() => photos.addAll(got));
    }
    _asking = false;
  }

  void _turned(int page) {
    setState(() {
      at = page;
      zoomed = false;
    });
    _moreIfNear();
  }

  void _step(int by) {
    final to = at + by;
    if (to < 0 || to >= photos.length) return;
    pages.animateToPage(
      to,
      duration: const Duration(milliseconds: 200),
      curve: Curves.easeOut,
    );
  }

  @override
  Widget build(BuildContext context) {
    final f = photos[at];
    // The app bar sets the system bars' colors; without it they go black.
    return AnnotatedRegion<SystemUiOverlayStyle>(
      value: Theme.of(context).appBarTheme.systemOverlayStyle!,
      child: _keys(f),
    );
  }

  Widget _keys(FileInfo f) {
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.arrowRight): () => _step(1),
        const SingleActivator(LogicalKeyboardKey.arrowLeft): () => _step(-1),
        const SingleActivator(LogicalKeyboardKey.escape): () =>
            Navigator.maybePop(context),
      },
      child: Focus(
        autofocus: true,
        child: Scaffold(
          appBar: bars
              ? ColumnAppBar(
                  title: PageTitle(f.name, subtitle: fileMeta(f)),
                  actions: _actions(context, widget.c, widget.folder, f),
                )
              : null,
          body: Stack(
            children: [
              // A pinch must not turn the page, nor a drag in a photo that
              // is zoomed in.
              Listener(
                onPointerDown: (_) => setState(() => fingers++),
                onPointerUp: (_) => setState(() => fingers--),
                onPointerCancel: (_) => setState(() => fingers--),
                child: PageView.builder(
                  key: const Key('photos'),
                  controller: pages,
                  // Also loads the photo on either side.
                  allowImplicitScrolling: true,
                  physics: zoomed || fingers > 1
                      ? const NeverScrollableScrollPhysics()
                      : null,
                  onPageChanged: _turned,
                  itemCount: photos.length,
                  itemBuilder: (context, i) => _Photo(
                    key: ValueKey(photos[i].path),
                    c: widget.c,
                    folder: widget.folder,
                    file: photos[i],
                    current: i == at,
                    onTap: () => setState(() => bars = !bars),
                    onFlick: _step,
                    onZoomed: (z) {
                      if (z != zoomed) setState(() => zoomed = z);
                    },
                  ),
                ),
              ),
              // A mouse does not swipe.
              if (!widget.c.host.isPhone && bars) ...[
                if (at > 0)
                  _side(Alignment.centerLeft, 'Previous', LinePaths.back, -1),
                if (at < photos.length - 1)
                  _side(
                    Alignment.centerRight,
                    'Next',
                    LinePaths.chevronRight,
                    1,
                  ),
              ],
            ],
          ),
        ),
      ),
    );
  }

  Widget _side(Alignment where, String name, String icon, int by) => Align(
    alignment: where,
    child: Padding(
      padding: const EdgeInsets.all(Space.s),
      child: IconButton(
        key: Key('photo-${name.toLowerCase()}'),
        tooltip: name,
        style: IconButton.styleFrom(
          backgroundColor: MaxColors.of(context).raised,
        ),
        icon: LineIcon(icon, size: 20),
        onPressed: () => _step(by),
      ),
    ),
  );
}

/// One photo, fitted to the window. Pinch, the mouse wheel or a double tap
/// zoom in.
class _Photo extends StatefulWidget {
  const _Photo({
    super.key,
    required this.c,
    required this.folder,
    required this.file,
    required this.current,
    required this.onTap,
    required this.onFlick,
    required this.onZoomed,
  });

  final AppController c;
  final FolderInfo folder;
  final FileInfo file;

  /// Not one of the neighbours loaded ahead.
  final bool current;
  final VoidCallback onTap;

  /// To the next (1) or the previous (-1) photo.
  final ValueChanged<int> onFlick;
  final ValueChanged<bool> onZoomed;

  @override
  State<_Photo> createState() => _PhotoState();
}

class _PhotoState extends State<_Photo> with SingleTickerProviderStateMixin {
  final view = TransformationController();
  late final AnimationController _move = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 180),
  )..addListener(() => view.value = _path!.evaluate(_move));
  Matrix4Tween? _path;
  Offset _spot = Offset.zero;

  /// How far one finger moved a photo that is not zoomed in; null for
  /// any other gesture.
  double? _drag;

  bool get zoomed => view.value.getMaxScaleOnAxis() > 1.01;

  @override
  void initState() {
    super.initState();
    view.addListener(() {
      if (widget.current) widget.onZoomed(zoomed);
    });
  }

  @override
  void didUpdateWidget(_Photo old) {
    super.didUpdateWidget(old);
    if (old.current && !widget.current) view.value = Matrix4.identity();
  }

  @override
  void dispose() {
    _move.dispose();
    view.dispose();
    super.dispose();
  }

  void _doubleTap() {
    const scale = 2.5;
    final to = zoomed
        ? Matrix4.identity()
        // The spot under the finger stays there.
        : (Matrix4.identity()
            ..translateByDouble(
              _spot.dx * (1 - scale),
              _spot.dy * (1 - scale),
              0,
              1,
            )
            ..scaleByDouble(scale, scale, 1, 1));
    _path = Matrix4Tween(begin: view.value, end: to);
    _move.forward(from: 0);
  }

  /// A fast flick or a mouse drag can go to the zoom view instead of the
  /// pages: it takes a gesture whose first move is long. Such a gesture
  /// turns the page from here.
  void _dragEnd(ScaleEndDetails d) {
    final far = _drag ?? 0;
    _drag = null;
    final speed = d.velocity.pixelsPerSecond.dx;
    if (far.abs() < 60 && speed.abs() < 300 || far == 0) return;
    widget.onFlick(far < 0 ? 1 : -1);
  }

  @override
  Widget build(BuildContext context) {
    final f = widget.file;
    final host = widget.c.host;
    return GestureDetector(
      onTap: widget.onTap,
      onDoubleTapDown: (d) => _spot = d.localPosition,
      onDoubleTap: _doubleTap,
      child: InteractiveViewer(
        transformationController: view,
        maxScale: 8,
        onInteractionStart: (d) =>
            _drag = zoomed || d.pointerCount > 1 ? null : 0,
        onInteractionUpdate: (d) {
          final far = _drag;
          if (far == null) return;
          _drag = d.pointerCount > 1 ? null : far + d.focalPointDelta.dx;
        },
        onInteractionEnd: _dragEnd,
        child: SizedBox.expand(
          child: Image(
            image: PhotoImage(
              app: widget.c.app,
              host: host,
              folder: widget.folder,
              path: f.path,
              modifiedMs: f.modifiedMs,
            ),
            fit: BoxFit.contain,
            semanticLabel: f.name,
            // The small one of the list until the photo is read.
            frameBuilder: (_, image, frame, _) => frame != null
                ? image
                : Image(
                    image: FileThumb(
                      host: host,
                      location: widget.folder.location,
                      path: f.path,
                      modifiedMs: f.modifiedMs,
                      px: 400,
                    ),
                    fit: BoxFit.contain,
                    excludeFromSemantics: true,
                    errorBuilder: (_, _, _) => const SizedBox.shrink(),
                  ),
            errorBuilder: (_, e, _) => Center(
              child: Padding(
                padding: const EdgeInsets.all(Space.xl),
                child: Text(
                  e is NoThumbnail
                      ? 'Syncmax cannot show this photo. Another app may.'
                      : errorText(e),
                  key: const Key('photo-error'),
                  textAlign: TextAlign.center,
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// A photo of a folder at full size, or as large as is worth keeping.
@immutable
class PhotoImage extends ImageProvider<PhotoImage> {
  const PhotoImage({
    required this.app,
    required this.host,
    required this.folder,
    required this.path,
    required this.modifiedMs,
  });

  final SyncmaxApp app;
  final Host host;
  final FolderInfo folder;
  final String path;
  final int modifiedMs;

  static const _limit = 100 * 1024 * 1024;

  /// The longer side. Three photos are in memory at once, at 4 bytes per
  /// pixel: 27 MB each on a phone for a 4:3 one.
  int get _px => host.isPhone ? 3072 : 4096;

  @override
  Future<PhotoImage> obtainKey(ImageConfiguration configuration) =>
      SynchronousFuture(this);

  @override
  ImageStreamCompleter loadImage(PhotoImage key, ImageDecoderCallback decode) =>
      // More than one frame: a GIF moves.
      MultiFrameImageStreamCompleter(codec: _load(decode), scale: 1);

  Future<ui.Codec> _load(ImageDecoderCallback decode) async {
    try {
      final file = await app.readFile(
        folderId: folder.id,
        path: path,
        limit: _limit,
      );
      if (!file.cut) {
        try {
          return await _decode(decode, file.bytes);
        } catch (e) {
          debugPrint('no decoder for $path, asking the OS: $e');
        }
      }
      // HEIC on Windows, camera raw files, and huge ones.
      final bytes = await host.thumbnail(
        folder.location,
        path,
        video: false,
        px: 2048,
      );
      if (bytes == null) throw const NoThumbnail();
      try {
        return await _decode(decode, bytes);
      } catch (e) {
        debugPrint('no decoder for the OS picture of $path: $e');
        throw const NoThumbnail();
      }
    } catch (_) {
      // Read it again the next time it shows: it may be there by then.
      Future.microtask(() => PaintingBinding.instance.imageCache.evict(this));
      rethrow;
    }
  }

  Future<ui.Codec> _decode(ImageDecoderCallback decode, Uint8List bytes) async {
    final buffer = await ui.ImmutableBuffer.fromUint8List(bytes);
    final codec = await decode(
      buffer,
      // One side only: the decoder keeps the shape.
      getTargetSize: (w, h) => math.max(w, h) <= _px
          ? const ui.TargetImageSize()
          : w >= h
          ? ui.TargetImageSize(width: _px)
          : ui.TargetImageSize(height: _px),
    );
    return _Tried(codec, await codec.getNextFrame());
  }

  @override
  bool operator ==(Object other) =>
      other is PhotoImage &&
      other.folder.id == folder.id &&
      other.path == path &&
      other.modifiedMs == modifiedMs;

  @override
  int get hashCode => Object.hash(folder.id, path, modifiedMs);
}

/// A codec whose first frame is out already. Some files pass as a picture
/// and fail there: an AVIF on Windows.
class _Tried implements ui.Codec {
  _Tried(this._codec, this._first);

  final ui.Codec _codec;
  ui.FrameInfo? _first;

  @override
  int get frameCount => _codec.frameCount;

  @override
  int get repetitionCount => _codec.repetitionCount;

  @override
  Future<ui.FrameInfo> getNextFrame() async {
    final first = _first;
    _first = null;
    return first ?? await _codec.getNextFrame();
  }

  @override
  void dispose() {
    _first?.image.dispose();
    _codec.dispose();
  }
}

/// How much of a text file shows. Laying out more in one piece would
/// freeze a phone for a moment.
const textLimit = 256 * 1024;

/// The text in [file], or null if it is not text. A cut file ends at its
/// last whole line.
String? textOf(FileBytes file) {
  var b = file.bytes;
  if (file.cut) {
    final end = b.lastIndexOf(0x0a);
    if (end > 0) b = Uint8List.sublistView(b, 0, end);
  }
  String text;
  if (b.length >= 2 &&
      (b[0] == 0xff && b[1] == 0xfe || b[0] == 0xfe && b[1] == 0xff)) {
    // UTF-16, as some Windows programs save it.
    final order = b[0] == 0xff ? Endian.little : Endian.big;
    final data = ByteData.sublistView(b);
    text = String.fromCharCodes([
      for (var i = 2; i + 1 < b.length; i += 2) data.getUint16(i, order),
    ]);
  } else if (b.contains(0)) {
    return null;
  } else {
    try {
      text = utf8.decode(b);
    } on FormatException {
      // An old file in a one-byte encoding: Latin-1 reads most of it right.
      text = latin1.decode(b);
    }
  }
  return text.replaceAll('\r\n', '\n');
}

/// A text or Markdown file.
class TextPage extends StatefulWidget {
  const TextPage({
    super.key,
    required this.c,
    required this.folder,
    required this.file,
  });

  final AppController c;
  final FolderInfo folder;
  final FileInfo file;

  @override
  State<TextPage> createState() => _TextPageState();
}

class _TextPageState extends State<TextPage> {
  bool loading = true;
  bool cut = false;
  String? text;
  String? error;

  @override
  void initState() {
    super.initState();
    _read();
  }

  Future<void> _read() async {
    try {
      final file = await widget.c.app.readFile(
        folderId: widget.folder.id,
        path: widget.file.path,
        limit: textLimit,
      );
      text = textOf(file);
      cut = file.cut;
    } catch (e) {
      error = errorText(e);
    }
    if (mounted) setState(() => loading = false);
  }

  Future<void> _link(String url) async {
    final messenger = ScaffoldMessenger.of(context);
    try {
      await widget.c.host.openLink(url);
    } catch (e) {
      messenger.showSnackBar(SnackBar(content: Text(errorText(e))));
    }
  }

  @override
  Widget build(BuildContext context) {
    final f = widget.file;
    return Scaffold(
      appBar: ColumnAppBar(
        title: PageTitle(f.name, subtitle: fileMeta(f)),
        actions: _actions(context, widget.c, widget.folder, f),
      ),
      body: LayoutBuilder(
        builder: (context, box) => _body(Space.page(box.maxWidth)),
      ),
    );
  }

  Widget _body(EdgeInsets page) {
    final text = this.text;
    if (loading || error != null || text == null || text.trim().isEmpty) {
      return Padding(
        padding: page,
        child: loading
            ? const LoadingBar()
            : error != null
            ? Note(danger: true, child: Text(error!))
            : EmptyHint(
                text == null
                    ? 'This file does not look like text. Another app may '
                          'open it.'
                    : 'This file is empty.',
              ),
      );
    }
    final note = !cut
        ? null
        : const Padding(
            padding: EdgeInsets.only(bottom: Space.l),
            child: Note(
              icon: LinePaths.info,
              child: Text(
                'This is the start of a long file. Open it in another app to '
                'see the rest.',
              ),
            ),
          );
    if (viewOf(widget.file.path) == FileView.markdown) {
      return MarkdownView(
        text: text,
        padding: page,
        header: note,
        onLink: _link,
      );
    }
    final style = Theme.of(context).textTheme.bodyLarge!;
    final prose = const {'txt', 'text'}.contains(extensionOf(f.path));
    return ListView(
      padding: page,
      children: [
        ?note,
        SelectableText(
          text,
          key: const Key('file-text'),
          style: prose ? style : monospace(style.copyWith(fontSize: 13)),
        ),
      ],
    );
  }

  FileInfo get f => widget.file;
}
