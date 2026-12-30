// Small building blocks the screens share, drawn in the family look.

import 'package:material_ui/material_ui.dart';

import 'line_icon.dart';
import 'theme.dart';

/// A scrolling page whose content stays in a centered column on a wide
/// window (docs/DESIGN.md, Shape and size).
class PageList extends StatelessWidget {
  const PageList({super.key, required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) =>
        ListView(padding: Space.page(box.maxWidth), children: children),
  );
}

/// A section heading with an optional count at the right, as Readmax's
/// "All books 12".
class SectionTitle extends StatelessWidget {
  const SectionTitle(this.title, {super.key, this.count});

  final String title;
  final String? count;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return Padding(
      padding: const EdgeInsets.only(top: Space.xs, bottom: Space.m),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.baseline,
        textBaseline: TextBaseline.alphabetic,
        children: [
          Expanded(child: Text(title, style: text.titleMedium)),
          if (count != null) Text(count!, style: text.bodySmall),
        ],
      ),
    );
  }
}

/// A short message in a fill card: a result, a hint or (with [danger]) an
/// error.
class Note extends StatelessWidget {
  const Note({super.key, required this.child, this.icon, this.danger = false});

  final Widget child;
  final String? icon;
  final bool danger;

  @override
  Widget build(BuildContext context) {
    final c = MaxColors.of(context);
    final tone = danger ? c.danger : c.ink;
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(Space.l),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (icon != null || danger) ...[
              LineIcon(icon ?? LinePaths.warning, size: 20, color: tone),
              const SizedBox(width: Space.m),
            ],
            Expanded(
              child: DefaultTextStyle.merge(
                style: TextStyle(color: tone),
                child: child,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// The plain sentence an empty list shows (docs/DESIGN.md, Empty states).
class EmptyHint extends StatelessWidget {
  const EmptyHint(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: Space.xl),
    child: Text(
      text,
      style: Theme.of(context).textTheme.bodyMedium!
          .copyWith(color: MaxColors.of(context).inkSoft),
    ),
  );
}

/// A row of actions along the bottom of a screen, on the side surface.
class ActionBar extends StatelessWidget {
  const ActionBar({super.key, required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final c = MaxColors.of(context);
    return DecoratedBox(
      decoration: BoxDecoration(
        color: c.side,
        border: Border(top: BorderSide(color: c.line)),
      ),
      child: SafeArea(
        top: false,
        child: Padding(
          padding: const EdgeInsets.all(Space.m),
          child: Wrap(
            spacing: Space.s,
            runSpacing: Space.s,
            alignment: WrapAlignment.center,
            children: children,
          ),
        ),
      ),
    );
  }
}

/// An app bar whose title lines up with the content column of [PageList]
/// on a wide window.
class ColumnAppBar extends StatelessWidget implements PreferredSizeWidget {
  const ColumnAppBar({
    super.key,
    required this.title,
    this.leading,
    this.actions,
  });

  /// In place of the back button.
  final Widget? leading;
  final Widget title;
  final List<Widget>? actions;

  @override
  Size get preferredSize => const Size.fromHeight(56);

  @override
  Widget build(BuildContext context) => ColoredBox(
    color: MaxColors.of(context).page,
    child: Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(
          maxWidth: Space.contentMax + 2 * Space.l,
        ),
        child: AppBar(leading: leading, title: title, actions: actions),
      ),
    ),
  );
}

/// A page title with a smaller second line under it (the folder a page is
/// about).
class PageTitle extends StatelessWidget {
  const PageTitle(this.title, {super.key, this.subtitle});

  final String title;
  final String? subtitle;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(title, overflow: TextOverflow.ellipsis),
        if (subtitle != null)
          Text(
            subtitle!,
            style: text.labelSmall,
            overflow: TextOverflow.ellipsis,
          ),
      ],
    );
  }
}

/// A file's name, with the folder it sits in as a caption, and an icon.
class FileHeading extends StatelessWidget {
  const FileHeading(this.path, {super.key, this.icon = LinePaths.file});

  /// Folder-relative, with `/`.
  final String path;
  final String icon;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final slash = path.lastIndexOf('/');
    final name = path.substring(slash + 1);
    final dir = slash < 0 ? null : path.substring(0, slash);
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Padding(
          padding: const EdgeInsets.only(top: 1),
          child: LineIcon(icon, size: 20),
        ),
        const SizedBox(width: Space.s),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(name, style: text.titleSmall),
              if (dir != null) Text('in $dir', style: text.bodySmall),
            ],
          ),
        ),
      ],
    );
  }
}

/// The family's search field, with a button that empties it.
class SearchField extends StatefulWidget {
  const SearchField({super.key, required this.hint, required this.onChanged});

  final String hint;
  final ValueChanged<String> onChanged;

  @override
  State<SearchField> createState() => _SearchFieldState();
}

class _SearchFieldState extends State<SearchField> {
  final _text = TextEditingController();

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  void _changed(String text) {
    setState(() {});
    widget.onChanged(text);
  }

  @override
  Widget build(BuildContext context) {
    final c = MaxColors.of(context);
    OutlineInputBorder border(BorderSide side) => OutlineInputBorder(
      borderRadius: BorderRadius.circular(Radii.search),
      borderSide: side,
    );
    return TextField(
      controller: _text,
      onChanged: _changed,
      textInputAction: TextInputAction.search,
      decoration: InputDecoration(
        hintText: widget.hint,
        filled: true,
        fillColor: c.fill,
        prefixIcon: const Padding(
          padding: EdgeInsets.symmetric(horizontal: Space.m),
          child: LineIcon(LinePaths.search, size: 20),
        ),
        prefixIconConstraints: const BoxConstraints(minWidth: 44),
        suffixIcon: _text.text.isEmpty
            ? null
            : IconButton(
                key: const Key('search-clear'),
                tooltip: 'Clear',
                icon: const LineIcon(LinePaths.close, size: 20),
                onPressed: () {
                  _text.clear();
                  _changed('');
                },
              ),
        border: border(BorderSide.none),
        enabledBorder: border(BorderSide.none),
        focusedBorder: border(BorderSide(color: c.line)),
      ),
    );
  }
}

/// A thin bar while a list loads (docs/DESIGN.md, Progress bar).
class LoadingBar extends StatelessWidget {
  const LoadingBar({super.key});

  @override
  Widget build(BuildContext context) => const Padding(
    padding: EdgeInsets.symmetric(vertical: Space.xl),
    child: LinearProgressIndicator(),
  );
}

/// One option of a [ChoiceTrack].
class Choice<T> {
  const Choice(this.value, this.label, {this.icon, this.key});

  final T value;
  final String label;
  final String? icon;
  final Key? key;
}

/// A segmented control: the options side by side on a sheet-fill track,
/// the chosen one raised (docs/DESIGN.md, sheet fill). [onChanged] null
/// disables it.
class ChoiceTrack<T> extends StatelessWidget {
  const ChoiceTrack({
    super.key,
    required this.value,
    required this.options,
    required this.onChanged,
  });

  final T value;
  final List<Choice<T>> options;
  final ValueChanged<T>? onChanged;

  @override
  Widget build(BuildContext context) {
    final c = MaxColors.of(context);
    final track = Container(
      padding: const EdgeInsets.all(Space.xs),
      decoration: BoxDecoration(
        color: c.sheetFill,
        borderRadius: BorderRadius.circular(Radii.button + Space.xs),
      ),
      child: Row(
        children: [
          for (final o in options) Expanded(child: _segment(context, o)),
        ],
      ),
    );
    return onChanged == null ? Opacity(opacity: 0.45, child: track) : track;
  }

  Widget _segment(BuildContext context, Choice<T> o) {
    final c = MaxColors.of(context);
    final chosen = o.value == value;
    final tone = chosen ? c.ink : c.inkSoft;
    final radius = BorderRadius.circular(Radii.button);
    final change = onChanged;
    return Semantics(
      selected: chosen,
      button: true,
      child: Material(
        color: chosen ? c.raised : const Color(0x00000000),
        shape: RoundedRectangleBorder(
          borderRadius: radius,
          side: chosen ? BorderSide(color: c.line) : BorderSide.none,
        ),
        child: InkWell(
          key: o.key,
          borderRadius: radius,
          onTap: change == null || chosen ? null : () => change(o.value),
          child: Padding(
            padding: EdgeInsets.symmetric(
              vertical: Space.s,
              horizontal: o.icon == null ? Space.xs : Space.m,
            ),
            child: Row(
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                if (o.icon != null) ...[
                  LineIcon(o.icon!, size: 20, color: tone),
                  const SizedBox(width: Space.s),
                ],
                Flexible(
                  child: Text(
                    o.label,
                    textAlign: TextAlign.center,
                    style: Theme.of(context).textTheme.labelLarge!.copyWith(
                      color: tone,
                      fontWeight: chosen ? FontWeight.w600 : null,
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
