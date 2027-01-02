// What a file looks like in the Files page: its kind by extension, an icon
// for it, and the thumbnail the OS makes (D39).

import 'dart:async';
import 'dart:collection';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../host.dart';
import '../rust/api/app.dart';
import 'line_icon.dart';
import 'motion.dart';
import 'theme.dart';

enum FileKind { photo, video, audio, document, archive, other }

const _kinds = {
  FileKind.photo: 'jpg jpeg png gif webp bmp heic heif avif tif tiff dng svg',
  FileKind.video: 'mp4 m4v mov mkv webm avi 3gp wmv mpg mpeg',
  FileKind.audio: 'mp3 m4a aac flac ogg opus wav wma',
  FileKind.document:
      'pdf doc docx odt rtf txt md xls xlsx ods csv ppt pptx odp epub',
  FileKind.archive: 'zip 7z rar tar gz',
};

final _byExtension = {
  for (final e in _kinds.entries)
    for (final ext in e.value.split(' ')) ext: e.key,
};

/// `a/b.JPG` -> `jpg`; '' without one.
String extensionOf(String path) {
  final name = path.substring(path.lastIndexOf('/') + 1);
  final dot = name.lastIndexOf('.');
  return dot < 1 ? '' : name.substring(dot + 1).toLowerCase();
}

FileKind kindOf(String path) =>
    _byExtension[extensionOf(path)] ?? FileKind.other;

/// A file's type in words: `JPG photo`, `MD document`, `RS file`.
String typeText(String path) {
  final extension = extensionOf(path).toUpperCase();
  final kind = kindOf(path);
  final word = kind == FileKind.other ? 'file' : kind.name;
  return extension.isEmpty ? 'File' : '$extension $word';
}

String kindIcon(FileKind kind) => switch (kind) {
  FileKind.photo => LinePaths.image,
  FileKind.video => LinePaths.video,
  FileKind.audio => LinePaths.music,
  FileKind.document => LinePaths.document,
  FileKind.archive => LinePaths.archive,
  FileKind.other => LinePaths.file,
};

/// Whether the OS may have a thumbnail for this kind. Android makes them
/// for pictures and videos; Windows also for covers and first pages.
bool mayHaveThumbnail(FileKind kind, {required bool phone}) => switch (kind) {
  FileKind.photo || FileKind.video => true,
  FileKind.audio || FileKind.document => !phone,
  FileKind.archive || FileKind.other => false,
};

/// Lets a few thumbnails load at a time, the last asked first: that is
/// what the user is looking at after a long scroll.
class _Queue {
  static const _atOnce = 4;
  final _waiting = Queue<Completer<void>>();
  int _running = 0;

  Future<T> run<T>(Future<T> Function() work) async {
    if (_running >= _atOnce) {
      final turn = Completer<void>();
      _waiting.addLast(turn);
      await turn.future;
    } else {
      _running++;
    }
    try {
      return await work();
    } finally {
      // Hand the place on, or give it back.
      if (_waiting.isEmpty) {
        _running--;
      } else {
        _waiting.removeLast().complete();
      }
    }
  }
}

final _queue = _Queue();

class NoThumbnail implements Exception {
  const NoThumbnail();
}

/// The OS thumbnail of one version of a file. Flutter's image cache holds
/// the loaded ones, up to its size limit, and they are kept nowhere else.
@immutable
class FileThumb extends ImageProvider<FileThumb> {
  const FileThumb({
    required this.host,
    required this.location,
    required this.path,
    required this.modifiedMs,
    required this.px,
  });

  final Host host;
  final String location;
  final String path;

  /// Part of the key: a changed file gets a new thumbnail.
  final int modifiedMs;

  /// The longer side, in device pixels.
  final int px;

  @override
  Future<FileThumb> obtainKey(ImageConfiguration configuration) =>
      SynchronousFuture(this);

  @override
  ImageStreamCompleter loadImage(FileThumb key, ImageDecoderCallback decode) =>
      OneFrameImageStreamCompleter(_load(decode));

  Future<ImageInfo> _load(ImageDecoderCallback decode) async {
    final Uint8List? bytes;
    try {
      bytes = await _queue.run(
        () => host.thumbnail(
          location,
          path,
          video: kindOf(path) == FileKind.video,
          px: px,
        ),
      );
    } catch (_) {
      // Perhaps in use for a moment: ask again the next time it shows. A
      // file without a thumbnail stays in the cache and is not asked again.
      scheduleMicrotask(() => PaintingBinding.instance.imageCache.evict(this));
      rethrow;
    }
    if (bytes == null) throw const NoThumbnail();
    final codec = await decode(
      await ui.ImmutableBuffer.fromUint8List(bytes),
      getTargetSize: (w, h) {
        // Windows may answer with a larger one than asked.
        final scale = math.min(1, px / math.max(w, h));
        return ui.TargetImageSize(
          width: math.max(1, (w * scale).round()),
          height: math.max(1, (h * scale).round()),
        );
      },
    );
    return ImageInfo(image: (await codec.getNextFrame()).image);
  }

  @override
  bool operator ==(Object other) =>
      other is FileThumb &&
      other.location == location &&
      other.path == path &&
      other.modifiedMs == modifiedMs &&
      other.px == px;

  @override
  int get hashCode => Object.hash(location, path, modifiedMs, px);
}

/// A square with a file's thumbnail, or the icon of its kind until there
/// is one. A new file on its way shows a ring, which fades into the
/// thumbnail once the file is here (D45). A file removed from this device
/// shows a cloud (D47). [large] is a tile of the grid;
/// else the start of a row.
class FilePreview extends StatefulWidget {
  const FilePreview({
    super.key,
    required this.host,
    required this.location,
    required this.file,
    required this.large,
    this.moving = false,
  });

  final Host host;
  final String location;
  final FileInfo file;
  final bool large;

  /// Files come in now, so a ring turns.
  final bool moving;

  @override
  State<FilePreview> createState() => _FilePreviewState();
}

class _FilePreviewState extends State<FilePreview> {
  /// The file came in while this showed: the ring stays, full, until the
  /// thumbnail is ready.
  bool _arrived = false;

  /// A picture of this file showed. It stays while a newer one loads: a
  /// phone cannot set the date of a file it received, so the next scan
  /// finds another date and the thumbnail is read again.
  bool _pictured = false;

  @override
  void didUpdateWidget(FilePreview old) {
    super.didUpdateWidget(old);
    if (old.file.path != widget.file.path) {
      _arrived = false;
      _pictured = false;
    } else if (!old.file.local && widget.file.local) {
      _arrived = true;
    } else if (!widget.file.local) {
      _arrived = false;
      _pictured = false;
    }
  }

  Widget _ring(int? percent) => ArrivingRing(
    percent: percent,
    moving: widget.moving,
    size: widget.large ? 44 : 28,
  );

  @override
  Widget build(BuildContext context) {
    final FilePreview(:host, :location, :file, :large) = widget;
    final c = MaxColors.of(context);
    final kind = kindOf(file.name);
    final icon = _icon(context, kind);
    final waiting = KeyedSubtree(
      key: const ValueKey('waiting'),
      child: !file.local || _arrived
          ? _ring(file.local ? 100 : file.percent)
          : icon,
    );
    final pictured = !file.isDir && mayHaveThumbnail(kind, phone: host.isPhone);
    final away = !file.isDir && file.removed;
    final thumb = away
        ? CrossFade(
            child: KeyedSubtree(key: const ValueKey('away'), child: icon),
          )
        : !file.local
        ? CrossFade(child: waiting)
        : !pictured
        ? CrossFade(
            child: KeyedSubtree(key: const ValueKey('icon'), child: icon),
          )
        : Image(
            image: FileThumb(
              host: host,
              location: location,
              path: file.path,
              modifiedMs: file.modifiedMs,
              px: large ? 400 : 160,
            ),
            fit: BoxFit.cover,
            excludeFromSemantics: true,
            gaplessPlayback: true,
            errorBuilder: (_, _, _) => icon,
            frameBuilder: (_, image, frame, ready) {
              final picture = Stack(
                key: const ValueKey('picture'),
                fit: StackFit.expand,
                children: [
                  image,
                  if (large && kind == FileKind.video) const _VideoMark(),
                ],
              );
              if (ready || frame != null) _pictured = true;
              if (ready) return picture;
              // `image` is the last picture until the first frame.
              return CrossFade(child: _pictured ? picture : waiting);
            },
          );
    return ClipRRect(
      borderRadius: BorderRadius.circular(large ? Radii.field : Space.s),
      child: ColoredBox(
        color: large ? c.fill : const Color(0x00000000),
        child: thumb,
      ),
    );
  }

  Widget _icon(BuildContext context, FileKind kind) {
    final FilePreview(:file, :large) = widget;
    final extension = extensionOf(file.name);
    final icon = LineIcon(
      file.isDir
          ? LinePaths.folder
          : file.removed
          ? LinePaths.cloud
          : kindIcon(kind),
      size: large ? 32 : 22,
      semanticLabel: file.isDir ? 'Folder' : 'File',
    );
    if (!large || file.isDir || extension.isEmpty) return Center(child: icon);
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(Space.s),
        child: FittedBox(
          fit: BoxFit.scaleDown,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              icon,
              const SizedBox(height: Space.xs),
              Text(
                extension.toUpperCase(),
                style: Theme.of(context).textTheme.labelSmall,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Tells a video's still from a photo.
class _VideoMark extends StatelessWidget {
  const _VideoMark();

  @override
  Widget build(BuildContext context) {
    final c = MaxColors.of(context);
    return Align(
      alignment: Alignment.bottomLeft,
      child: Container(
        margin: const EdgeInsets.all(Space.s),
        padding: const EdgeInsets.all(Space.xs),
        decoration: BoxDecoration(color: c.raised, shape: BoxShape.circle),
        child: LineIcon(LinePaths.video, size: 16, color: c.ink),
      ),
    );
  }
}
