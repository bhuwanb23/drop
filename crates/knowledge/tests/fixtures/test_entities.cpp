#include "widget.hpp"

namespace ui {

class Widget {
public:
    int Render(int width);
private:
    int Secret();
};

int Widget::Render(int width) {
    // BODY_MARKER_CPP
    return width + 1;
}

int Widget::Secret() {
    return Render(1);
}

template <typename T>
T Identity(T value) {
    return value;
}

struct Point {
    int x;
};

} // namespace ui

TEST(WidgetTest, Renders) {
    EXPECT_EQ(1, 1);
}
