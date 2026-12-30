idf_component_register(
    SRCS "test_main.c" "test_ogg_opus.c" "test_rec_name.c" "test_app_sm.c" "test_bat_line.c" "test_bat_curve.c"
         "../../main/ogg_opus.c" "../../main/rec_name.c" "../../main/app_sm.c" "../../main/bat_line.c" "../../main/bat_curve.c"
    INCLUDE_DIRS "." "../../main"
    REQUIRES unity
    WHOLE_ARCHIVE)
