// The Max family look (docs/DESIGN.md) as Flutter themes. Every color,
// radius and gap the screens use comes from here, so a change to the
// family look is a change to this file only.

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'line_icon.dart';

/// The family's color tokens, by the names docs/DESIGN.md uses.
@immutable
class MaxColors extends ThemeExtension<MaxColors> {
  const MaxColors({
    required this.page,
    required this.side,
    required this.raised,
    required this.fill,
    required this.sheetFill,
    required this.ink,
    required this.inkSoft,
    required this.line,
    required this.hover,
    required this.press,
    required this.accentSoft,
    required this.onAccent,
    required this.danger,
  });

  final Color page;
  final Color side;
  final Color raised;
  final Color fill;
  final Color sheetFill;
  final Color ink;
  final Color inkSoft;
  final Color line;
  final Color hover;
  final Color press;
  final Color accentSoft;
  final Color onAccent;
  final Color danger;

  /// The app icon's tile; the same in both looks.
  /// A QR code needs dark on light to scan, whatever the look.
  static const qrPaper = Color(0xFFFFFFFF);

  static const light = MaxColors(
    page: Color(0xFFFFFFFF),
    side: Color(0xFFF6F6F5),
    raised: Color(0xFFFFFFFF),
    fill: Color(0xFFF1F1EF),
    sheetFill: Color(0xFFF1F1EF),
    ink: Color(0xFF121212),
    inkSoft: Color(0xFF5F6166),
    line: Color(0xFFE3E3E0),
    hover: Color(0x0D121212), // ink at 5%
    press: Color(0x1A121212), // ink at 10%
    accentSoft: Color(0x14121212), // ink at 8%
    onAccent: Color(0xFFFFFFFF),
    danger: Color(0xFFB3261E),
  );

  static const dark = MaxColors(
    page: Color(0xFF0F1012),
    side: Color(0xFF16171A),
    raised: Color(0xFF1C1D21),
    fill: Color(0xFF202226),
    sheetFill: Color(0xFF2E3035),
    ink: Color(0xFFECECEA),
    inkSoft: Color(0xFF9B9EA4),
    line: Color(0xFF2B2D32),
    hover: Color(0x0FECECEA), // ink at 6%
    press: Color(0x1FECECEA), // ink at 12%
    accentSoft: Color(0x1AECECEA), // ink at 10%
    onAccent: Color(0xFF121212),
    danger: Color(0xFFF2B8B5),
  );

  static MaxColors of(BuildContext context) =>
      Theme.of(context).extension<MaxColors>()!;

  @override
  MaxColors copyWith() => this;

  @override
  MaxColors lerp(MaxColors? other, double t) {
    if (other == null) return this;
    Color l(Color a, Color b) => Color.lerp(a, b, t)!;
    return MaxColors(
      page: l(page, other.page),
      side: l(side, other.side),
      raised: l(raised, other.raised),
      fill: l(fill, other.fill),
      sheetFill: l(sheetFill, other.sheetFill),
      ink: l(ink, other.ink),
      inkSoft: l(inkSoft, other.inkSoft),
      line: l(line, other.line),
      hover: l(hover, other.hover),
      press: l(press, other.press),
      accentSoft: l(accentSoft, other.accentSoft),
      onAccent: l(onAccent, other.onAccent),
      danger: l(danger, other.danger),
    );
  }
}

/// Gaps on the family's 4 px grid.
abstract final class Space {
  static const double xs = 4;
  static const double s = 8;
  static const double m = 12;
  static const double l = 16;
  static const double xl = 24;

  /// On a wide window the content column stops here and centers.
  static const double contentMax = 720;

  /// Side padding that keeps content in a centered column of at most
  /// [contentMax] on a window [width] wide.
  static EdgeInsets page(double width, {double vertical = l}) {
    final side = width > contentMax + 2 * l ? (width - contentMax) / 2 : l;
    return EdgeInsets.symmetric(horizontal: side, vertical: vertical);
  }
}

/// Corner radii, by the thing they round.
abstract final class Radii {
  static const double field = 12;
  static const double card = 18;
  static const double button = 20;
  static const double sheet = 28;

  /// A search field: half its 48 px height, a pill.
  static const double search = 24;
}

/// The family look for [brightness]. [platform] picks the system font:
/// Roboto on Android, Segoe UI Variable on Windows.
ThemeData maxTheme(Brightness brightness, {TargetPlatform? platform}) {
  final c = brightness == Brightness.dark ? MaxColors.dark : MaxColors.light;
  final p = platform ?? defaultTargetPlatform;
  final family = switch (p) {
    TargetPlatform.android => 'Roboto',
    TargetPlatform.windows => 'Segoe UI Variable Text',
    _ => null,
  };
  const fallback = ['Segoe UI', 'Roboto'];

  final scheme = ColorScheme(
    brightness: brightness,
    primary: c.ink,
    onPrimary: c.onAccent,
    primaryContainer: c.fill,
    onPrimaryContainer: c.ink,
    secondary: c.ink,
    onSecondary: c.onAccent,
    secondaryContainer: Color.alphaBlend(c.accentSoft, c.page),
    onSecondaryContainer: c.ink,
    tertiary: c.ink,
    onTertiary: c.onAccent,
    error: c.danger,
    onError: c.page,
    errorContainer: Color.alphaBlend(c.danger.withValues(alpha: 0.1), c.page),
    onErrorContainer: c.danger,
    surface: c.page,
    onSurface: c.ink,
    onSurfaceVariant: c.inkSoft,
    surfaceContainerLowest: c.page,
    surfaceContainerLow: c.side,
    surfaceContainer: c.fill,
    surfaceContainerHigh: c.fill,
    surfaceContainerHighest: c.sheetFill,
    outline: c.line,
    outlineVariant: c.line,
    inverseSurface: c.ink,
    onInverseSurface: c.onAccent,
    inversePrimary: c.page,
    shadow: const Color(0xFF000000),
    scrim: const Color(0x61000000), // black at 38%
    // No Material tint: raised surfaces keep the token colors.
    surfaceTint: const Color(0x00000000),
  );

  TextStyle s(double size, FontWeight w, {Color? color, double? spacing}) =>
      TextStyle(
        fontFamily: family,
        fontFamilyFallback: fallback,
        fontSize: size,
        fontWeight: w,
        color: color ?? c.ink,
        letterSpacing: spacing ?? 0,
        height: 1.35,
      );

  // Sizes from docs/DESIGN.md, Type.
  final text = TextTheme(
    headlineSmall: s(22, FontWeight.w600, spacing: -0.2),
    titleLarge: s(22, FontWeight.w600, spacing: -0.2),
    titleMedium: s(16, FontWeight.w600),
    titleSmall: s(15, FontWeight.w600),
    bodyLarge: s(15, FontWeight.w400),
    bodyMedium: s(15, FontWeight.w400),
    bodySmall: s(13, FontWeight.w400, color: c.inkSoft),
    labelLarge: s(15, FontWeight.w500),
    labelMedium: s(13, FontWeight.w500),
    labelSmall: s(12, FontWeight.w500, color: c.inkSoft),
  );

  WidgetStateProperty<Color?> overlay(Color base) =>
      WidgetStateProperty.resolveWith((states) {
        if (states.contains(WidgetState.pressed)) {
          return base.withValues(alpha: 0.12);
        }
        if (states.contains(WidgetState.hovered) ||
            states.contains(WidgetState.focused)) {
          return base.withValues(alpha: 0.06);
        }
        return null;
      });

  // A disabled control is the same control at 45% (DESIGN.md, Shape).
  Color dim(Color color) => color.withValues(alpha: color.a * 0.45);

  const buttonSize = Size(0, 40);
  const buttonPad = EdgeInsets.symmetric(horizontal: 18);
  const pill = StadiumBorder();

  return ThemeData(
    useMaterial3: true,
    brightness: brightness,
    colorScheme: scheme,
    platform: platform,
    fontFamily: family,
    fontFamilyFallback: fallback,
    textTheme: text,
    scaffoldBackgroundColor: c.page,
    canvasColor: c.page,
    dividerColor: c.line,
    hoverColor: c.hover,
    highlightColor: c.press,
    focusColor: c.press,
    // Pressed and hovered states show as flat overlays, as on the web
    // siblings; no ripple.
    splashFactory: NoSplash.splashFactory,
    extensions: [c],
    appBarTheme: AppBarTheme(
      backgroundColor: c.page,
      foregroundColor: c.ink,
      elevation: 0,
      scrolledUnderElevation: 0,
      surfaceTintColor: const Color(0x00000000),
      centerTitle: false,
      toolbarHeight: 56,
      titleSpacing: Space.l,
      titleTextStyle: text.titleLarge,
      iconTheme: IconThemeData(color: c.ink, size: 24),
      actionsIconTheme: IconThemeData(color: c.ink, size: 24),
      // The system bars take the page color (DESIGN.md, What they share).
      systemOverlayStyle: SystemUiOverlayStyle(
        statusBarColor: c.page,
        statusBarIconBrightness: brightness == Brightness.dark
            ? Brightness.light
            : Brightness.dark,
        statusBarBrightness: brightness,
        systemNavigationBarColor: c.page,
        systemNavigationBarIconBrightness: brightness == Brightness.dark
            ? Brightness.light
            : Brightness.dark,
      ),
    ),
    iconTheme: IconThemeData(color: c.ink, size: 24),
    // The app bar's back button draws the family's line chevron.
    actionIconTheme: ActionIconThemeData(
      backButtonIconBuilder: (_) => const LineIcon(LinePaths.back),
    ),
    cardTheme: CardThemeData(
      color: c.fill,
      elevation: 0,
      margin: EdgeInsets.zero,
      surfaceTintColor: const Color(0x00000000),
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(Radii.card),
      ),
    ),
    filledButtonTheme: FilledButtonThemeData(
      style: ButtonStyle(
        minimumSize: const WidgetStatePropertyAll(buttonSize),
        padding: const WidgetStatePropertyAll(buttonPad),
        shape: const WidgetStatePropertyAll(pill),
        iconSize: const WidgetStatePropertyAll(20),
        elevation: const WidgetStatePropertyAll(0),
        textStyle: WidgetStatePropertyAll(
          text.labelLarge!.copyWith(fontWeight: FontWeight.w600),
        ),
        backgroundColor: WidgetStateProperty.resolveWith(
          (st) => st.contains(WidgetState.disabled) ? dim(c.ink) : c.ink,
        ),
        foregroundColor: WidgetStatePropertyAll(c.onAccent),
        iconColor: WidgetStatePropertyAll(c.onAccent),
        overlayColor: overlay(c.onAccent),
      ),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: ButtonStyle(
        minimumSize: const WidgetStatePropertyAll(buttonSize),
        padding: const WidgetStatePropertyAll(buttonPad),
        shape: const WidgetStatePropertyAll(pill),
        iconSize: const WidgetStatePropertyAll(20),
        textStyle: WidgetStatePropertyAll(text.labelLarge),
        backgroundColor: WidgetStatePropertyAll(c.raised),
        foregroundColor: WidgetStateProperty.resolveWith(
          (st) => st.contains(WidgetState.disabled) ? dim(c.ink) : c.ink,
        ),
        iconColor: WidgetStateProperty.resolveWith(
          (st) => st.contains(WidgetState.disabled) ? dim(c.ink) : c.ink,
        ),
        side: WidgetStateProperty.resolveWith(
          (st) => BorderSide(
            color: st.contains(WidgetState.disabled) ? dim(c.line) : c.line,
          ),
        ),
        overlayColor: overlay(c.ink),
      ),
    ),
    textButtonTheme: TextButtonThemeData(
      style: ButtonStyle(
        minimumSize: const WidgetStatePropertyAll(buttonSize),
        padding: const WidgetStatePropertyAll(buttonPad),
        shape: const WidgetStatePropertyAll(pill),
        textStyle: WidgetStatePropertyAll(text.labelLarge),
        foregroundColor: WidgetStatePropertyAll(c.ink),
        overlayColor: overlay(c.ink),
      ),
    ),
    iconButtonTheme: IconButtonThemeData(
      style: ButtonStyle(
        minimumSize: const WidgetStatePropertyAll(Size(48, 48)),
        foregroundColor: WidgetStatePropertyAll(c.ink),
        overlayColor: overlay(c.ink),
      ),
    ),
    inputDecorationTheme: InputDecorationTheme(
      filled: true,
      fillColor: c.raised,
      contentPadding: const EdgeInsets.symmetric(horizontal: 14, vertical: 14),
      labelStyle: text.bodyLarge!.copyWith(color: c.inkSoft),
      // Flutter draws a floated label at 75%: 15 becomes about 11.
      floatingLabelStyle: text.bodyLarge!.copyWith(color: c.ink),
      hintStyle: text.bodyLarge!.copyWith(color: c.inkSoft),
      border: _fieldBorder(c.line),
      enabledBorder: _fieldBorder(c.line),
      disabledBorder: _fieldBorder(dim(c.line)),
      focusedBorder: _fieldBorder(c.ink, width: 1.5),
      errorBorder: _fieldBorder(c.danger),
      focusedErrorBorder: _fieldBorder(c.danger, width: 1.5),
    ),
    textSelectionTheme: TextSelectionThemeData(
      cursorColor: c.ink,
      selectionColor: c.ink.withValues(alpha: 0.18),
      selectionHandleColor: c.ink,
    ),
    snackBarTheme: SnackBarThemeData(
      behavior: SnackBarBehavior.floating,
      backgroundColor: c.ink,
      contentTextStyle: text.bodyMedium!.copyWith(color: c.onAccent),
      actionTextColor: c.onAccent,
      elevation: 0,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(Radii.field),
      ),
    ),
    tooltipTheme: TooltipThemeData(
      decoration: BoxDecoration(
        color: c.ink,
        borderRadius: BorderRadius.circular(8),
      ),
      textStyle: text.labelMedium!.copyWith(color: c.onAccent),
    ),
    dividerTheme: DividerThemeData(color: c.line, thickness: 1, space: 1),
    progressIndicatorTheme: ProgressIndicatorThemeData(
      color: c.ink,
      linearTrackColor: c.fill,
      circularTrackColor: c.fill,
    ),
    popupMenuTheme: PopupMenuThemeData(
      color: c.raised,
      surfaceTintColor: const Color(0x00000000),
      textStyle: text.bodyLarge,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(Radii.field),
        side: BorderSide(color: c.line),
      ),
    ),
    dialogTheme: DialogThemeData(
      backgroundColor: c.raised,
      surfaceTintColor: const Color(0x00000000),
      titleTextStyle: text.titleMedium,
      contentTextStyle: text.bodyMedium,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(Radii.sheet),
      ),
    ),
    bottomSheetTheme: BottomSheetThemeData(
      backgroundColor: c.raised,
      surfaceTintColor: const Color(0x00000000),
      dragHandleColor: c.line,
      dragHandleSize: const Size(36, 4),
      shape: const RoundedRectangleBorder(
        borderRadius: BorderRadius.vertical(top: Radius.circular(Radii.sheet)),
      ),
    ),
  );
}

OutlineInputBorder _fieldBorder(Color color, {double width = 1}) =>
    OutlineInputBorder(
      borderRadius: BorderRadius.circular(Radii.field),
      borderSide: BorderSide(color: color, width: width),
    );
