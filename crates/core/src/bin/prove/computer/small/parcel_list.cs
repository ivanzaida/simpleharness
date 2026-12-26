using System;
using System.Collections.ObjectModel;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Data;
using System.Windows.Interop;

[assembly: AssemblyTitle("Parcel List")]
[assembly: AssemblyProduct("Parcel List")]

public class Parcel {
  public int Number { get; set; }
  public string For { get; set; }
  public string Harbour { get; set; }
  public int Grams { get; set; }
  public string State { get; set; }
}

class ParcelList : Window {
  const int ExtendedStyle = -20, NoActivate = 0x08000000, ToolWindow = 0x80;
  static readonly bool unseen = Environment.GetEnvironmentVariable("SIMPLEHARNESS_UNSEEN") == "1";
  static readonly string folder = AppDomain.CurrentDomain.BaseDirectory;

  readonly DataGrid grid = new DataGrid { AutoGenerateColumns = false, CanUserAddRows = false, CanUserDeleteRows = false };
  readonly TextBlock said = new TextBlock { Margin = new Thickness(12, 0, 0, 0), VerticalAlignment = VerticalAlignment.Center };

  [System.Runtime.InteropServices.DllImport("user32.dll")]
  static extern int SetWindowLong(IntPtr window, int which, int value);

  [System.Runtime.InteropServices.DllImport("user32.dll")]
  static extern int GetWindowLong(IntPtr window, int which);

  ParcelList() {
    Title = "Parcel List";
    Width = 760;
    Height = 520;
    if (unseen) {
      ShowActivated = false;
      ShowInTaskbar = false;
      WindowStartupLocation = WindowStartupLocation.Manual;
      Left = SystemParameters.VirtualScreenLeft + SystemParameters.VirtualScreenWidth + 200;
      Top = SystemParameters.VirtualScreenTop;
    } else {
      WindowStartupLocation = WindowStartupLocation.CenterScreen;
    }
    var parcels = File.ReadLines(Path.Combine(folder, "parcels.csv")).Skip(1).Select(line => line.Split(',')).Select(part => new Parcel {
      Number = int.Parse(part[0], CultureInfo.InvariantCulture),
      For = part[1],
      Harbour = part[2],
      Grams = int.Parse(part[3], CultureInfo.InvariantCulture),
      State = part[4],
    });
    grid.ItemsSource = new ObservableCollection<Parcel>(parcels);
    foreach (var name in new[] { "Number", "For", "Harbour", "Grams", "State" }) {
      grid.Columns.Add(new DataGridTextColumn { Header = name, Binding = new Binding(name), IsReadOnly = name != "State", Width = new DataGridLength(1, DataGridLengthUnitType.Star) });
    }
    var save = new Button { Content = "Save", Padding = new Thickness(16, 4, 16, 4) };
    save.Click += delegate { Save(); };
    var below = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(12) };
    below.Children.Add(save);
    below.Children.Add(said);
    DockPanel.SetDock(below, Dock.Bottom);
    var all = new DockPanel();
    all.Children.Add(below);
    all.Children.Add(grid);
    Content = all;
  }

  protected override void OnSourceInitialized(EventArgs happened) {
    base.OnSourceInitialized(happened);
    if (!unseen) return;
    var window = new WindowInteropHelper(this).Handle;
    SetWindowLong(window, ExtendedStyle, GetWindowLong(window, ExtendedStyle) | NoActivate | ToolWindow);
  }

  void Save() {
    grid.CommitEdit(DataGridEditingUnit.Row, true);
    var lines = grid.Items.Cast<Parcel>().Select(each => string.Join(",", each.Number, each.For, each.Harbour, each.Grams, each.State));
    File.WriteAllLines(Path.Combine(folder, "saved.csv"), new[] { "Number,For,Harbour,Grams,State" }.Concat(lines));
    said.Text = "Saved.";
  }

  [STAThread]
  static void Main() {
    new Application().Run(new ParcelList());
  }
}
