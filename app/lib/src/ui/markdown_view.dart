// Markdown drawn with the app's own text styles (D40). The parser is the
// Dart team's `markdown` package; nothing here loads anything from the
// network, so opening a note tells nobody.

import 'package:flutter/gestures.dart';
import 'package:markdown/markdown.dart' as md;
import 'package:material_ui/material_ui.dart';

import 'line_icon.dart';
import 'theme.dart';

/// The blocks of [text] as a list of selectable paragraphs. [header] comes
/// first and scrolls along.
class MarkdownView extends StatefulWidget {
  const MarkdownView({
    super.key,
    required this.text,
    required this.padding,
    required this.onLink,
    this.header,
  });

  final String text;
  final EdgeInsets padding;
  final Widget? header;

  /// A tapped web link.
  final ValueChanged<String> onLink;

  @override
  State<MarkdownView> createState() => _MarkdownViewState();
}

final _frontMatter = RegExp(r'^---\n(.*?\n)---(?:\n|$)', dotAll: true);

class _MarkdownViewState extends State<MarkdownView> {
  late List<md.Node> blocks = _parse(widget.text);

  /// By link element, so that a rebuild uses them again.
  final _taps = Map<md.Element, TapGestureRecognizer>.identity();

  static List<md.Node> _parse(String text) {
    // Notes apps put settings on top; as Markdown they would be a heading.
    final settings = _frontMatter.firstMatch(text);
    return [
      if (settings != null) md.Element('pre', [md.Text(settings[1]!)]),
      ...md.Document(
        extensionSet: md.ExtensionSet.gitHubFlavored,
        encodeHtml: false,
      ).parse(settings == null ? text : text.substring(settings.end)),
    ];
  }

  void _dropTaps() {
    for (final t in _taps.values) {
      t.dispose();
    }
    _taps.clear();
  }

  @override
  void didUpdateWidget(MarkdownView old) {
    super.didUpdateWidget(old);
    if (old.text == widget.text) return;
    _dropTaps();
    blocks = _parse(widget.text);
  }

  @override
  void dispose() {
    _dropTaps();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final head = widget.header == null ? 0 : 1;
    return ListView.builder(
      padding: widget.padding,
      itemCount: blocks.length + head,
      itemBuilder: (context, i) =>
          i < head ? widget.header! : _block(blocks[i - head]),
    );
  }

  Widget _gap(Widget child, {double top = 0}) => Padding(
    padding: EdgeInsets.only(top: top, bottom: Space.m),
    child: child,
  );

  Widget _block(md.Node node) {
    final text = Theme.of(context).textTheme;
    final c = MaxColors.of(context);
    if (node is! md.Element) return _gap(_line([node], text.bodyLarge!));
    final inside = node.children ?? const <md.Node>[];
    switch (node.tag) {
      case 'h1':
        return _gap(_line(inside, text.titleLarge!), top: Space.s);
      case 'h2':
        return _gap(
          _line(inside, text.titleLarge!.copyWith(fontSize: 18)),
          top: Space.s,
        );
      case 'h3':
        return _gap(_line(inside, text.titleMedium!), top: Space.xs);
      case 'h4' || 'h5' || 'h6':
        return _gap(_line(inside, text.titleSmall!), top: Space.xs);
      case 'pre':
        return _gap(
          Container(
            width: double.infinity,
            padding: const EdgeInsets.all(Space.m),
            decoration: BoxDecoration(
              color: c.fill,
              borderRadius: BorderRadius.circular(Radii.field),
            ),
            child: SelectableText(
              node.textContent.trimRight(),
              style: monospace(text.bodySmall!.copyWith(color: c.ink)),
            ),
          ),
        );
      case 'blockquote':
        return _gap(
          Container(
            padding: const EdgeInsets.only(left: Space.m),
            decoration: BoxDecoration(
              border: Border(left: BorderSide(color: c.line, width: 3)),
            ),
            child: _column(inside),
          ),
        );
      case 'ul' || 'ol':
        return _list(node);
      case 'hr':
        return _gap(const Divider(), top: Space.xs);
      case 'table':
        return _gap(_table(node));
      case 'section':
        return _column(inside); // the footnotes
      default:
        return _gap(_line(inside, text.bodyLarge!));
    }
  }

  /// Blocks inside a block. Loose text between them, as in a short list
  /// item, is a paragraph of its own.
  Widget _column(List<md.Node> nodes) {
    final out = <Widget>[];
    var loose = <md.Node>[];
    void flush() {
      if (loose.any((n) => n is! md.Text || n.text.trim().isNotEmpty)) {
        out.add(_gap(_line(loose, Theme.of(context).textTheme.bodyLarge!)));
      }
      loose = [];
    }

    for (final n in nodes) {
      if (n is md.Element && _blockTags.contains(n.tag)) {
        flush();
        out.add(_block(n));
      } else {
        loose.add(n);
      }
    }
    flush();
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: out);
  }

  static const _blockTags = {
    'p', 'pre', 'blockquote', 'ul', 'ol', 'hr', 'table', //
    'h1', 'h2', 'h3', 'h4', 'h5', 'h6',
  };

  Widget _list(md.Element list) {
    final style = Theme.of(context).textTheme.bodyLarge!;
    var number = int.tryParse(list.attributes['start'] ?? '') ?? 1;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        for (final item in list.children ?? const <md.Node>[])
          if (item is md.Element)
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                SizedBox(
                  width: MediaQuery.textScalerOf(context).scale(28),
                  // Else a screen reader reads all marks at once, apart
                  // from their items.
                  child: Semantics(
                    container: true,
                    child: switch (_box(item)) {
                      final md.Element box => Align(
                        alignment: Alignment.centerLeft,
                        child: LineIcon(
                          box.attributes['checked'] == null
                              ? LinePaths.box
                              : LinePaths.boxChecked,
                          size: 20,
                          semanticLabel: box.attributes['checked'] == null
                              ? 'Not done'
                              : 'Done',
                        ),
                      ),
                      null => Text(
                        list.tag == 'ol' ? '${number++}.' : '\u2022',
                        style: style,
                      ),
                    },
                  ),
                ),
                Expanded(child: _column(item.children ?? const [])),
              ],
            ),
      ],
    );
  }

  /// A task's check box: first in the item, or in its first paragraph.
  static md.Element? _box(md.Element item) {
    final first = item.children?.firstOrNull;
    if (first is! md.Element) return null;
    if (first.tag == 'input') return first;
    return first.tag == 'p' ? _box(first) : null;
  }

  Widget _table(md.Element table) {
    final text = Theme.of(context).textTheme;
    final rows = [
      for (final part in table.children!.cast<md.Element>())
        for (final row in part.children!.cast<md.Element>())
          row.children!.cast<md.Element>(),
    ];
    final wide = rows.fold(0, (n, r) => r.length > n ? r.length : n);
    return SingleChildScrollView(
      scrollDirection: Axis.horizontal,
      child: Table(
        defaultColumnWidth: const IntrinsicColumnWidth(),
        border: TableBorder.all(color: MaxColors.of(context).line),
        children: [
          for (final row in rows)
            TableRow(
              children: [
                for (var i = 0; i < wide; i++)
                  Padding(
                    padding: const EdgeInsets.all(Space.s),
                    child: i < row.length
                        ? _line(
                            row[i].children ?? const [],
                            row[i].tag == 'th'
                                ? text.titleSmall!
                                : text.bodyMedium!,
                          )
                        : const SizedBox.shrink(),
                  ),
              ],
            ),
        ],
      ),
    );
  }

  Widget _line(List<md.Node> nodes, TextStyle style) =>
      SelectableText.rich(TextSpan(style: style, children: _spans(nodes)));

  List<InlineSpan> _spans(List<md.Node> nodes, [TapGestureRecognizer? tap]) => [
    for (final n in nodes) _span(n, tap),
  ];

  InlineSpan _span(md.Node node, TapGestureRecognizer? tap) {
    if (node is! md.Element) {
      return TextSpan(text: node.textContent, recognizer: tap);
    }
    final c = MaxColors.of(context);
    final inside = node.children ?? const <md.Node>[];
    TextSpan styled(TextStyle? style) =>
        TextSpan(style: style, children: _spans(inside, tap));
    switch (node.tag) {
      case 'strong':
        return styled(const TextStyle(fontWeight: FontWeight.w600));
      case 'em':
        // Segoe UI Variable has no italic, and the drawn one is slanted
        // twice and too narrow. Segoe UI has a real one.
        return styled(
          TextStyle(
            fontStyle: FontStyle.italic,
            fontFamily: Theme.of(context).platform == TargetPlatform.windows
                ? 'Segoe UI'
                : null,
          ),
        );
      case 'del':
        return styled(const TextStyle(decoration: TextDecoration.lineThrough));
      case 'code':
        return TextSpan(
          text: node.textContent,
          style: monospace(TextStyle(backgroundColor: c.fill)),
          recognizer: tap,
        );
      case 'br':
        return const TextSpan(text: '\n');
      case 'img':
        final alt = node.attributes['alt'] ?? '';
        return TextSpan(
          text: alt.isEmpty ? '[picture]' : '[picture: $alt]',
          style: TextStyle(color: c.inkSoft),
          recognizer: tap,
        );
      case 'input':
        return const TextSpan(); // drawn as the item's mark
      case 'a':
        final to = node.attributes['href'] ?? '';
        if (!isWebLink(to)) return styled(null);
        return TextSpan(
          style: const TextStyle(decoration: TextDecoration.underline),
          children: _spans(
            inside,
            _taps[node] ??= TapGestureRecognizer()
              ..onTap = () => widget.onLink(to),
          ),
        );
      default:
        return styled(null);
    }
  }
}

/// Only these are handed to the OS: a note from elsewhere must not start a
/// program or open a local file by a `file:` link.
bool isWebLink(String url) {
  final scheme = Uri.tryParse(url)?.scheme;
  return scheme == 'https' || scheme == 'http';
}

/// [style] in the platform's fixed-width font.
TextStyle monospace(TextStyle style) => style.copyWith(
  fontFamily: 'monospace',
  fontFamilyFallback: const ['Cascadia Mono', 'Consolas', 'Menlo'],
);
