using System;
using System.Collections.Generic;

namespace FmAgent;

/// <summary>
/// The geometry of a synthetic pointer gesture, kept free of game types so the plugin's test
/// project can compile it on its own: the centre of an element's world bound and the points a
/// drag passes through. Coordinates are panel coordinates, the space of
/// <c>VisualElement.worldBound</c> and of a pointer event's <c>position</c>.
/// </summary>
internal static class PointerPath
{
    /// <summary>The most intermediate moves a drag may take.</summary>
    public const int MaxSteps = 40;

    /// <summary>The centre of a rectangle.</summary>
    public static (float X, float Y) Centre(float x, float y, float width, float height)
    {
        return (x + width / 2f, y + height / 2f);
    }

    /// <summary>
    /// The points of a drag after the press: <paramref name="steps"/> evenly spaced moves from
    /// <paramref name="from"/> towards <paramref name="to"/>, the last one on <paramref name="to"/>.
    /// A drag manipulator only starts once the pointer has moved past a threshold, so a drag
    /// takes at least one move and the first move is never the target itself unless there is one step.
    /// </summary>
    public static List<(float X, float Y)> Moves((float X, float Y) from, (float X, float Y) to, int steps)
    {
        if (steps < 1 || steps > MaxSteps)
        {
            throw new ArgumentException("steps is 1 to " + MaxSteps);
        }
        var moves = new List<(float X, float Y)>(steps);
        for (var i = 1; i <= steps; i++)
        {
            var t = (float)i / steps;
            moves.Add(i == steps ? to : (from.X + (to.X - from.X) * t, from.Y + (to.Y - from.Y) * t));
        }
        return moves;
    }
}
