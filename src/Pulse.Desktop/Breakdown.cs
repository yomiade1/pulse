using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;

namespace Pulse.Desktop;
public sealed class Donut : FrameworkElement
{
    public (double Value, System.Windows.Media.Color Color)[] Segments { get; set; } = [];
    public string Caption { get; set; } = "";
    public static readonly DependencyProperty CaptionBrushProperty=DependencyProperty.Register(nameof(CaptionBrush),typeof(Brush),typeof(Donut),new FrameworkPropertyMetadata(Brushes.Black,FrameworkPropertyMetadataOptions.AffectsRender));
    public Brush CaptionBrush=>(Brush)GetValue(CaptionBrushProperty);
    public static readonly DependencyProperty TrackBrushProperty=DependencyProperty.Register(nameof(TrackBrush),typeof(Brush),typeof(Donut),new FrameworkPropertyMetadata(Brushes.LightGray,FrameworkPropertyMetadataOptions.AffectsRender));
    public Brush TrackBrush=>(Brush)GetValue(TrackBrushProperty);
    public Donut(){SetResourceReference(CaptionBrushProperty,"Text");SetResourceReference(TrackBrushProperty,"Track");}

    protected override void OnRender(DrawingContext dc)
    {
        base.OnRender(dc);
        double radius = Math.Min(ActualWidth, ActualHeight) / 2 - 12;
        var center = new System.Windows.Point(ActualWidth / 2, ActualHeight / 2);
        double total = Segments.Sum(s => Math.Max(0, s.Value));
        dc.DrawEllipse(null, new System.Windows.Media.Pen(TrackBrush, 16), center, radius, radius);
        double angle = -90;
        foreach (var(value, color)in Segments)
        {
            double sweep = total > 0 ? Math.Max(0, value) / total * 359.99 : 0;
            if (sweep <= 0)
                continue;
            double start = angle * Math.PI / 180, end = (angle + sweep) * Math.PI / 180;
            var geometry = new StreamGeometry();
            using (var g = geometry.Open())
            {
                g.BeginFigure(new(center.X + radius * Math.Cos(start), center.Y + radius * Math.Sin(start)), false, false);
                g.ArcTo(new(center.X + radius * Math.Cos(end), center.Y + radius * Math.Sin(end)), new(radius, radius), 0, sweep > 180, SweepDirection.Clockwise, true, false);
            }

            dc.DrawGeometry(null, new System.Windows.Media.Pen(new SolidColorBrush(color), 16), geometry);
            angle += sweep;
        }

        var text = new FormattedText(Caption, System.Globalization.CultureInfo.CurrentCulture, System.Windows.FlowDirection.LeftToRight, new Typeface("Segoe UI"), 14, CaptionBrush, VisualTreeHelper.GetDpi(this).PixelsPerDip)
        {
            TextAlignment = TextAlignment.Center
        };
        dc.DrawText(text, new(center.X, center.Y - text.Height / 2));
    }
}
